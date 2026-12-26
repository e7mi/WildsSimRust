use std::path::Path;

use crate::csv_util::{write_csv, CsvTable};
use crate::error::{SimError, SimResult};
use crate::file_operation::{read_text, write_atomic};
use crate::parse_util::{parse_bool, parse_i32};

pub const GRID_CONFIG_CSV: &str = "conf/gridConfig.csv";

#[derive(Clone, Debug)]
pub struct LogicConfig {
    pub max_slot_size: i32,
    pub max_recent_skill_count: i32,
    pub max_charm_skill_count: i32,
    pub max_degree_of_parallelism: i32,
    pub allow_unavailable_equipments: bool,
    pub use_calc_upper_charm: bool,
    pub artian_skill_count: i32,
    pub default_my_set_name: String,
}

impl Default for LogicConfig {
    fn default() -> Self {
        LogicConfig {
            max_slot_size: 4,
            max_recent_skill_count: 20,
            max_charm_skill_count: 3,
            max_degree_of_parallelism: -1,
            allow_unavailable_equipments: false,
            use_calc_upper_charm: true,
            artian_skill_count: 2,
            default_my_set_name: "マイセット".to_string(),
        }
    }
}

impl LogicConfig {
    pub fn load(conf_csv: &Path) -> SimResult<LogicConfig> {
        let mut config = LogicConfig::default();
        let text = match read_text(conf_csv) {
            Ok(text) => text,
            Err(error) => {
                return Err(SimError(format!(
                    "設定ファイル {} の読み込みに失敗しました。: {}",
                    conf_csv.display(),
                    error
                )))
            }
        };
        let table = crate::csv_util::CsvTable::parse(&text)?;
        if let Some(row) = table.rows.first() {
            config.max_slot_size =
                get_i32(&table, row, "スロットの最大の大きさ", config.max_slot_size);
            config.max_recent_skill_count = get_i32(
                &table,
                row,
                "最近使ったスキルの記憶容量",
                config.max_recent_skill_count,
            );
            config.max_charm_skill_count = get_i32(
                &table,
                row,
                "追加護石のスキル最大個数",
                config.max_charm_skill_count,
            );
            config.max_degree_of_parallelism = get_i32(
                &table,
                row,
                "最大並列処理数",
                config.max_degree_of_parallelism,
            );
            config.allow_unavailable_equipments = get_bool(
                &table,
                row,
                "入手不可装備の利用有無",
                config.allow_unavailable_equipments,
            );
            config.use_calc_upper_charm = get_bool(
                &table,
                row,
                "下位互換護石の検出有無",
                config.use_calc_upper_charm,
            );
            config.artian_skill_count = get_i32(
                &table,
                row,
                "アーティア武器のスキル数",
                config.artian_skill_count,
            );
            config.default_my_set_name = get_string(
                &table,
                row,
                "マイセットのデフォルト名",
                &config.default_my_set_name,
            );
        }
        if !(0..=4).contains(&config.max_slot_size) {
            return Err(SimError(format!(
                "設定ファイル {} のスロットの最大の大きさ {} が不正です。0 から 4 の範囲で指定してください。",
                conf_csv.display(),
                config.max_slot_size
            )));
        }
        Ok(config)
    }
}

#[derive(Clone, Debug)]
pub struct ViewConfig {
    pub default_limit: String,
    pub no_skill_name: String,
    pub use_saved_column_indexes: bool,
}

impl Default for ViewConfig {
    fn default() -> Self {
        ViewConfig {
            default_limit: "100".to_string(),
            no_skill_name: "スキル選択".to_string(),
            // The original leaves this off when viewConfig.csv has no data row.
            use_saved_column_indexes: false,
        }
    }
}

impl ViewConfig {
    pub fn load(conf_csv: &Path) -> SimResult<ViewConfig> {
        let mut config = ViewConfig::default();
        let text = match read_text(conf_csv) {
            Ok(text) => text,
            Err(error) => {
                return Err(SimError(format!(
                    "設定ファイル {} の読み込みに失敗しました。: {}",
                    conf_csv.display(),
                    error
                )))
            }
        };
        let table = crate::csv_util::CsvTable::parse(&text)?;
        if let Some(row) = table.rows.first() {
            config.default_limit =
                get_string(&table, row, "デフォルトの頑張り度", &config.default_limit);
            config.no_skill_name =
                get_string(&table, row, "スキル未選択時の表示", &config.no_skill_name);
            // With a data row present, the original's per-item default is 有.
            config.use_saved_column_indexes =
                get_yes_no(&table, row, "グリッドの列順保存有無", true);
        }
        Ok(config)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GridOrders {
    pub result: Vec<usize>,
    pub myset: Vec<usize>,
}

impl GridOrders {
    pub fn identity(result_count: usize, myset_count: usize) -> GridOrders {
        GridOrders {
            result: (0..result_count).collect(),
            myset: (0..myset_count).collect(),
        }
    }

    // A broken or outdated grid file only affects column layout, so fall back
    // to the default order instead of blocking startup.
    pub fn load(path: &Path) -> GridOrders {
        let text = match read_text(path) {
            Ok(text) => text,
            Err(_) => return GridOrders::identity(0, 0),
        };
        let table = match CsvTable::parse(&text) {
            Ok(table) => table,
            Err(_) => return GridOrders::identity(0, 0),
        };
        let Some(row) = table.rows.first() else {
            return GridOrders::identity(0, 0);
        };
        let result = table
            .get(row, "結果列順")
            .map(parse_order)
            .unwrap_or_default();
        let myset = table
            .get(row, "マイセット列順")
            .map(parse_order)
            .unwrap_or_default();
        GridOrders { result, myset }
    }

    pub fn save(&self, path: &Path) -> SimResult<()> {
        let headers = vec!["結果列順".to_string(), "マイセット列順".to_string()];
        let rows = vec![vec![join_order(&self.result), join_order(&self.myset)]];
        let text = write_csv(&headers, &rows)?;
        write_atomic(path, text.as_bytes()).map_err(|error| {
            SimError(format!(
                "ファイル {} への書き込みに失敗しました。: {}",
                path.display(),
                error
            ))
        })
    }

    pub fn result_or_default(&self, count: usize) -> Vec<usize> {
        if is_valid_order(&self.result, count) {
            self.result.clone()
        } else {
            (0..count).collect()
        }
    }

    pub fn myset_or_default(&self, count: usize) -> Vec<usize> {
        if is_valid_order(&self.myset, count) {
            self.myset.clone()
        } else {
            (0..count).collect()
        }
    }
}

pub fn is_valid_order(order: &[usize], count: usize) -> bool {
    if order.len() != count {
        return false;
    }
    let mut seen = vec![false; count];
    order
        .iter()
        .all(|&column| column < count && !std::mem::replace(&mut seen[column], true))
}

pub fn move_column(order: &mut Vec<usize>, from_column: usize, to_column: usize) -> bool {
    if from_column == to_column {
        return false;
    }
    let (Some(from), Some(to)) = (
        order.iter().position(|&c| c == from_column),
        order.iter().position(|&c| c == to_column),
    ) else {
        return false;
    };
    let column = order.remove(from);
    order.insert(to, column);
    true
}

fn parse_order(value: &str) -> Vec<usize> {
    value
        .split_whitespace()
        .filter_map(|part| part.parse::<usize>().ok())
        .collect()
}

fn join_order(order: &[usize]) -> String {
    order
        .iter()
        .map(|column| column.to_string())
        .collect::<Vec<_>>()
        .join(" ")
}

fn get_yes_no(table: &CsvTable, row: &crate::csv_util::CsvRow, name: &str, default: bool) -> bool {
    match table.get(row, name).ok().map(str::trim) {
        Some("有") => true,
        // The original only enables this for "有"; keep shared config files identical.
        Some(_) => false,
        None => default,
    }
}

fn get_string(
    table: &crate::csv_util::CsvTable,
    row: &crate::csv_util::CsvRow,
    name: &str,
    default: &str,
) -> String {
    table.get(row, name).ok().unwrap_or(default).to_string()
}

fn get_i32(
    table: &crate::csv_util::CsvTable,
    row: &crate::csv_util::CsvRow,
    name: &str,
    default: i32,
) -> i32 {
    match table.get(row, name).ok() {
        Some(value) => parse_i32(value, default),
        None => default,
    }
}

fn get_bool(
    table: &crate::csv_util::CsvTable,
    row: &crate::csv_util::CsvRow,
    name: &str,
    default: bool,
) -> bool {
    match table.get(row, name).ok() {
        Some(value) => parse_bool(value, default),
        None => default,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_file(name: &str) -> std::path::PathBuf {
        std::env::temp_dir()
            .join(format!("wildssim-config-{}", uuid::Uuid::new_v4()))
            .join(name)
    }

    fn write_view_config(path: &Path, value: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            path,
            format!(
                "デフォルトの頑張り度,スキル未選択時の表示,グリッドの列順保存有無\n50,選択,{}\n",
                value
            ),
        )
        .unwrap();
    }

    #[test]
    fn view_config_reads_yes_no_column_order_flag() {
        let path = temp_file("viewConfig.csv");
        write_view_config(&path, "無");
        let config = ViewConfig::load(&path).unwrap();
        assert!(!config.use_saved_column_indexes);
        assert_eq!(config.default_limit, "50");
        write_view_config(&path, "有");
        assert!(ViewConfig::load(&path).unwrap().use_saved_column_indexes);
        for off in ["true", "false", "unknown"] {
            write_view_config(&path, off);
            assert!(!ViewConfig::load(&path).unwrap().use_saved_column_indexes);
        }
        std::fs::write(
            &path,
            "デフォルトの頑張り度,スキル未選択時の表示\n50,選択\n",
        )
        .unwrap();
        assert!(ViewConfig::load(&path).unwrap().use_saved_column_indexes);
        std::fs::write(
            &path,
            "デフォルトの頑張り度,スキル未選択時の表示,グリッドの列順保存有無\n",
        )
        .unwrap();
        assert!(!ViewConfig::load(&path).unwrap().use_saved_column_indexes);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn grid_orders_roundtrip_and_validate() {
        let path = temp_file("gridConfig.csv");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let orders = GridOrders {
            result: vec![2, 0, 1],
            myset: vec![1, 0, 2],
        };
        orders.save(&path).unwrap();
        let loaded = GridOrders::load(&path);
        assert_eq!(loaded.result_or_default(3), vec![2, 0, 1]);
        assert_eq!(loaded.myset_or_default(3), vec![1, 0, 2]);
        // Wrong length or duplicates fall back to the default order.
        assert_eq!(loaded.result_or_default(4), vec![0, 1, 2, 3]);
        let broken = GridOrders {
            result: vec![0, 0, 1],
            myset: vec![0, 1, 9],
        };
        assert_eq!(broken.result_or_default(3), vec![0, 1, 2]);
        assert_eq!(broken.myset_or_default(3), vec![0, 1, 2]);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn grid_orders_missing_or_corrupt_file_is_identity() {
        let path = temp_file("missing.csv");
        let loaded = GridOrders::load(&path);
        assert_eq!(loaded.result_or_default(15), (0..15).collect::<Vec<_>>());
        assert_eq!(loaded.myset_or_default(16), (0..16).collect::<Vec<_>>());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "not,a,grid\nfile").unwrap();
        let loaded = GridOrders::load(&path);
        assert_eq!(loaded.result_or_default(15), (0..15).collect::<Vec<_>>());
        assert_eq!(loaded.myset_or_default(16), (0..16).collect::<Vec<_>>());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn move_column_moves_in_both_directions() {
        let mut order = vec![0, 1, 2, 3];
        assert!(move_column(&mut order, 0, 2));
        assert_eq!(order, vec![1, 2, 0, 3]);
        assert!(move_column(&mut order, 3, 1));
        assert_eq!(order, vec![3, 1, 2, 0]);
        assert!(!move_column(&mut order, 2, 2));
        assert!(!move_column(&mut order, 2, 9));
        assert_eq!(order, vec![3, 1, 2, 0]);
    }
}
