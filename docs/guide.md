# WildsSim Rust の詳細

## データフォルダ

次の順で探します。

1. 環境変数 `WILDSSIM_DATA_DIR`
2. 実行ファイルと同じフォルダ (`MHWilds_SKILL.csv` があるとき)
3. debug ビルドだけ、ビルド元の `crates/simmodel/data`

どれも無ければ、書き込める最初のフォルダに埋め込みデータを展開します。

1. 実行ファイルのフォルダの `WildsSimData`
2. `%LOCALAPPDATA%\WildsSim`
3. 一時フォルダの `WildsSimData`

展開先の `MHWilds_*.csv` は、起動のたびに exe に入っている版へそろえます。
`conf/` (設定) と `save/` (護石・マイセットなど) は、無いときだけ作ります。
1 と 2 で見つかったフォルダのマスタは書き換えません。

`save/` と `conf/` の CSV は UTF-8 で保存してください。別の文字コードのファイルがあると、
文字化けしたまま上書きしないよう、起動時にエラーで止まります。
列順の `conf/gridConfig.csv` だけは、読めなければ既定の列順に戻します。

同じデータフォルダで 2 つ同時に起動すると、後から保存した側の内容だけが残ります。

## 構成

- `crates/simmodel`: 画面に依存しない部分
  - `simulator.rs`: データの読み込みと登録・削除
  - `job.rs`: 別スレッドでの検索の開始・進捗・中断
  - `searcher.rs`: 検索条件を探索エンジンの入力に変換し、答えを装備の組に戻す
  - `solver.rs`: 探索エンジン (厳密解を返す分枝限定法)
  - `charm_import.rs`: 泣シミュ形式の護石データの読み取り
- `crates/wildssim`: egui / eframe の画面

`solver.rs` を使うのは `searcher.rs` と、護石の上位互換を調べる `charm_appraiser.rs` だけです。

画面に出るバージョンはゲームデータの版、リリースのタグはアプリの版です。

## テスト

```powershell
cargo test --release --workspace --all-targets
cargo run --release -p simmodel --example bench
```

依存クレートを変えたら `python tools/licenses.py` で許諾文の一覧を作り直します。

検索と保存が前提にしている条件と、その証明・反例は `verification/INVARIANTS.md` にあります。
