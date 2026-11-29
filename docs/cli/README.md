# MathLang Unified CLI v0.1

MLDSN-CLI-001 の Rust CLI。数学処理・証明・MIRP/ReasonScript は既存 API を呼び出す。
実装仕様は [cli/SPECIFICATION.md](../../cli/SPECIFICATION.md)、実測判定は [FINAL_ACCEPTANCE](../../cli/reports/FINAL_ACCEPTANCE.md)。

```sh
cargo install --path cli --locked --offline
mathlang --help
mathlang doctor --format json
mathlang verify verification/fixtures/MV-01.json --output ./evidence/example --format json
mathlang pipeline usm --output ./evidence/pipeline --format json
```

`pipeline` はDSN経路で計算可能か先に判定し、計算できた件だけをLeanで検査する。Linuxでは未封印のビルド検査（Evidenceではない）になる。詳細は[コマンド](COMMAND_REFERENCE.md#pipelinedsn経路--lean)。

`verify` と `pipeline` の出力先は新規ディレクトリ。他のコマンドの `--output` は新規ファイルで、通常はJSON応答を保存する。数式用の形式では、その形式の内容を保存する。
保存先も入力も上書きしない。json は標準出力に単一オブジェクト。text は整形済みEnvelopeを表示する。DSN 数式記法では、[厳密式の簡約](EXACT_CALCULATIONS.md#dsn-数式記法) の結果を1行で、[二次方程式](COMMAND_REFERENCE.md#dsn-記法の二次方程式) の途中式と解を行ごとに表示する。
`--quiet` はテキストと数式の標準出力を抑制し、JSONは維持する。診断はstderr。

計算結果・途中式・証明目標を [LaTeX・Markdown・HTML に出力](COMMAND_REFERENCE.md#latexmarkdownhtml-への出力) できる。
関数・方程式・連立方程式は [ブラウザ用の座標グラフに出力](COMMAND_REFERENCE.md#ブラウザでグラフを表示する) できる。
`mathlang serve` で [ブラウザの数式ワークベンチ](COMMAND_REFERENCE.md#ブラウザの数式ワークベンチ) を開ける。

[インストール](INSTALL.md) / [コマンド](COMMAND_REFERENCE.md) / [JSON](JSON_SCHEMA.md) / [終了コード](ERROR_CODES.md) / [例](EXAMPLES.md)
