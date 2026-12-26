# WildsSim Rust

モンスターハンターワイルズのスキルシミュレータです。Windows 10 / 11 (64-bit) で動きます。
EXXXI 氏の [WildsSim](https://github.com/EXXXI/WildsSim) を Rust に移植したものです。

## 使い方

Releases の `wildssim.exe` を実行します。インストールは不要です。

## 護石のインポート

[泣シミュ](https://mhwilds.wiki-db.com/sim/) の護石データを読み込めます。

1. 泣シミュの「お守りコピペ インポート/エクスポート」でエクスポートし、内容をコピーする
2. 護石設定タブの「護石インポート」に貼り付け、「読み込む」を押して確認に「はい」と答える

保存したテキストファイル (UTF-8) は「ファイルから読み込む」で選べます。
登録済みの追加護石は、読み込んだ内容に置き換わります。
無くなる護石を使ったマイセットと除外・固定の設定も消えます。

## ビルド

```powershell
cargo run -p wildssim --release
```

データの保存先とソースの構成は [docs/guide.md](docs/guide.md) にあります。

## ライセンス

[MIT License](LICENSE)。使用しているライブラリとフォントの許諾文は [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt) にあります。
不具合を原本の作者に問い合わせないでください。
