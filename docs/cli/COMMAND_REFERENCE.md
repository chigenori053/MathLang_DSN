# コマンド参照

共通オプションは `--format text|json|latex|markdown|html|graph`、`--output PATH`、`--config PATH`、`--quiet`、`--verbose`、`--help`、`--version`。
`--version` はルートで指定する。引数エラーも `--format json` で共通Envelopeになる。help/versionは通常のCLIテキスト。

| コマンド | 入力・処理 |
|---|---|
| `model check FILE` | 既存MathematicalModel JSON。既存ModelRegistry.registerで構造・型・次元・添字・義務IDを検査 |
| `model inspect FILE` | モデル全内容、ID/revision/content_hashを表示 |
| `model normalize FILE` | 型付き式の既存ir::normalizedを使用。定義、前提、invariant、全義務を正規化 |
| `verify FILE [--knowledge CATALOGUE]` | 既存 `{obligation,recipe,refutation}` またはProofObligation単体。単体はAuto/非否定。Lean証明は閉じたレシピで生成し、指定Knowledge（既定legacy）による検索計画を `knowledge_plans.json`、Knowledgeの出所・revisionを `environment.json` に記録 |
| `verify FILE --input-notation dsn` | DSN の命題を MathIR として型検査し、既存の Lean 検証を実行する |
| `verify usm` | 既存usm + auxiliaryの9件を3回。全27結果を保持 |
| `pipeline INPUT [--knowledge CATALOGUE] [--lean-isolation auto\|sealed\|linux-unsealed\|skip]` | 2段階の検証経路。INPUTは要求JSON、そのディレクトリ、または `usm`。段階1（DSN経路）で全件を判定し、計算可能な件だけを段階2（Lean）へ渡す。詳細は下記 |
| `proof plan FILE [--knowledge CATALOGUE]` | 同じ義務入力。既定はlegacy Knowledge。`--knowledge` はKnowledgeUnit配列または単体で、legacyを置き換える（両方必要なら累積版 `all_with_legacy.json`）。既存dsn::plan、上限1000ノード |
| `proof plan FILE --dsn-output` | 型検査済みの前提と目標をDSN記法で表示する。証明探索の結果はJSONで確認できる |
| `proof plan FILE --input-notation dsn` | DSN の命題を型検査し、MathIR の義務、探索計画、Lean 命題を返す |
| `proof counterexample FILE` | 既存有限探索、予算1000。候補と元の義務を保持。formal_status=UNKNOWN |
| `knowledge inspect FILE` | KnowledgeUnit単体または配列。既存KnowledgeSpaceで依存・循環を検査。各unitの `formal_retrieval` と、結論形式別の件数 `summary.conclusion_formats` を表示 |
| `knowledge impact FILE --revision N` | ModelRegistryの既存履歴revisionを選択し、各モデルの依存と現在失効している義務を表示 |
| `knowledge update FILE` | 明示的OUT_OF_SCOPE、終了4 |
| `compare A B` | モデルの全構造・前提・義務・依存・Evidence参照を比較。順位付けしない |
| `evidence show DIR` | IDを名前とする既存Evidenceディレクトリ。整合性検査後に生情報を表示 |
| `evidence validate DIR` | 同じ読み取り専用検査。任意 `--obligation FILE`、`--registry FILE` |
| `solve TEXT` | 既存MIRP native solver/ReasonScript。結果・計画・SemanticStateを返す |
| `solve --input-notation dsn EQUATION` | DSN 数式記法の二次方程式を同じソルバーで解き、解と途中式を表示する。[二次方程式の記法](#dsn-記法の二次方程式) |
| `algebra EXPRESSION` | DSN の多項式を展開・簡約し、変数の代入、関数評価、2元1次連立方程式、総和、微積分を実行する。[代数式・関数・連立方程式の記法](#dsn-記法の代数式関数連立方程式) |
| `serve [--port PORT]` | ローカルブラウザの数式入力画面を起動する。[数式ワークベンチ](#ブラウザの数式ワークベンチ) |
| `compute FILE` | 平方根式の簡約・等値・大小比較、記述統計・分散・共分散・重み正規化・離散期待値・座標平面の幾何計算と全交点・単位付き古典物理計算・有限次元量子計算をKnowledgeから実行し、独立検算・説明・SemanticStateを返す。[入力と契約](EXACT_CALCULATIONS.md) |
| `compute FILE --input-notation dsn` | 分数と平方根の有限和を簡約・検算し、同じ記法で表示する。[DSN 数式記法](EXACT_CALCULATIONS.md#dsn-数式記法) |
| `compute FILE --dsn-output` | JSON入力の計算結果をDSN記法で表示する。統計、座標・ベクトル、物理量、行列・ブラケットを含む |
| `doctor` | 固定版、ReasonScript、Lean、Mathlib全package revision/cache、offline Cargo、sandbox、必要ファイル、設定を検査 |

モデル・義務の入力形式は既存契約を維持する。未知のfieldは終了2、未知の型/演算enumは終了4。
`operations`の文字列は既存モデルのメタデータであり、実行可能な演算は既存の型付きIRが決める。

Evidenceの対象義務は近傍4階層の `proof_obligations.json` から照合する。見つからなければ `--obligation` が必要。
`--registry` がなければ現在revisionの判定はnull。指定したRegistryで失効していれば終了7。
standalone Knowledgeのrevision=1は初回importの意味で、履歴revisionを推測しない。
impactは読み取り専用の現状分析。更新操作や仮想revisionの登録はしない。

## LaTeX・Markdown・HTML への出力

`compute`、`algebra`、`solve --input-notation dsn`、`proof plan`、`verify` で数式を出力できる。`compute` と `proof plan` では数式用の形式を選ぶと、`--dsn-output` を省略できる。`solve` の複数行の途中式と解は、一つの LaTeX 数式内で行分けする。

| 形式 | 内容 |
|---|---|
| `--format latex` | 数式モード用の LaTeX 断片。複数行には amsmath の `gathered` を使う |
| `--format markdown` | `$$` で囲った数式ブロック。数式対応の Markdown プレビューで表示できる |
| `--format html` | ブラウザで開ける HTML 文書。KaTeX を CDN から読み込んで描画する。読み込みや描画に失敗した場合は LaTeX ソースを表示する |

```sh
mathlang solve --input-notation dsn '\frac{x^{2}}{2}=1' \
  --format markdown --output solution.md
mathlang compute mirp/fixtures/calculation/quantum_density_matrix.json \
  --format html --output matrix.html
mathlang proof plan goal.dsn --input-notation dsn --format latex
```

数式は標準出力に出る。`--output` を指定すると同じ内容を新規ファイルへ保存する。`verify` の `--output` は証拠ディレクトリを指定し、数式は標準出力から保存できる。数式出力に失敗すると診断を標準エラー出力に返す。`--quiet` は標準出力を抑制する。

## ブラウザの数式ワークベンチ

```sh
cargo run --manifest-path cli/Cargo.toml --locked -- serve
```

表示された `http://127.0.0.1:8417/` をブラウザで開き、計算の種類を選んで DSN 数式を入力する。既存の `solve`、`algebra`、`compute` と同じ経路で計算・検算され、結果、途中式、描画可能な場合はグラフがページ内に表示される。グラフの点は既存の検算結果を参照する。途中式はソルバーの式変形や描画に使った標準形を表示する。

サーバーはループバックで待ち受ける。`--port` でポートを変更でき、`Ctrl+C` で停止する。数式の描画には KaTeX を使い、読み込めない場合は LaTeX ソースを表示する。グラフはネット接続なしで描画できる。

ループバック通信が可能な環境では、`cargo test --manifest-path cli/Cargo.toml --locked --test workbench -- --ignored` で HTTP 結合テストを実行できる。

## 三角関数と数学定数

```sh
mathlang algebra 'sin(π/6)=1/2' --format json
mathlang algebra '\cos(\frac{\pi}{4})'
mathlang algebra 'e^{2}'
mathlang algebra 'f(x)=\sin(x); f(\frac{\pi}{6})' --format graph --output sine.html
mathlang algebra 'tan(x)' --format graph --output tangent.html
```

- 三角関数は `sin(...)`、`cos(...)`、`tan(...)` または `\sin(...)`、`\cos(...)`、`\tan(...)` で入力する。角度はラジアン。`sin²x` と `cos²x` は関数値の二乗を表す。円周率は `π`、`pi`、`\pi`、自然対数の底は `e`、`ℯ`、`\mathrm{e}` で入力できる。`e^{2} \mid e=2` や多項式の仮引数などで名前を明示的に束縛した場合は変数として扱う。
- 厳密評価は `0`、`π/6`、`π/4`、`π/3`、`π/2` と周期・対称性で結び付く角を、有理数と平方根の有限和に変換する。`tan` の極に当たることが厳密に分かる角度は未定義として扱う。対応する厳密値が得られない数値式には `\approx` を付け、近似値だけでは等式の真偽を確定しない。JSON では `verification.status` と、確定した場合の `relation_holds` を確認できる。
- ワークベンチの「関数・微積分」では自由変数1個のグラフを描画し、評価を指定した場合は計算済みの点を示す。「数値式の計算・比較」では閉じた式や等式を評価する。`compute --input-notation dsn` で同じ数値式をファイルから読める。

## 指数関数と対数関数

`exp(x)` は自然指数関数、`ln(x)` は自然対数、`log(x)` は底10の常用対数。`\exp(x)`、`\ln(x)`、`\log(x)` とも書ける。実数の対数の引数は正数に限る。正でない場合は計算時にエラーを返し、グラフでは定義域内だけを描画する。

```sh
mathlang algebra 'ln(e)=1'
mathlang algebra 'exp(ln(2/3))'
mathlang algebra 'log(1/100)'
mathlang algebra 'f(x)=ln(x); f(e)' --format graph --output logarithm.html
```

`exp(0)=1`、`exp(1)=e`、`ln(e^{3/2})=3/2`、`log(1/100)=-2` などは厳密に評価する。`ln(2)` や `exp(2)` などは近似値を表示する。ワークベンチの「対数関数」入力例では、自然対数のグラフと厳密な評価点 `(e, 1)` を表示する。

### 科学関数を型付きIRとLeanで使う

```sh
printf '%s\n' 'ln(e)=1' > log-e.dsn
printf '%s\n' '\forall x : \mathbb{R}, {sin²x+cos²x=1}' > trig.dsn
mathlang compute log-e.dsn --input-notation dsn --emit-ir --format json
mathlang algebra 'ln(e)=1' --emit-ir --format json
mathlang verify log-e.dsn --input-notation dsn --output log-e-evidence --format json
mathlang verify trig.dsn --input-notation dsn --output trig-evidence --format json
```

`--emit-ir` は科学関数の式や等式に `result.math_ir` を追加する。計算時に使った構文木から型付きIRを作り、証明用DSNの比較式にも同じパーサーを使う。変数を含む証明では量化と型を明示する。

`ln` と `log` の引数、実数冪の底は正であることが必要。自然数リテラルを指数とする冪には正の底の条件を課さない。`tan` には余弦が非零であることが必要。計算で条件を厳密に確かめられない式は、証明命題の中で `0<x` や `cos(x)\ne 0` のように仮定を明示する。近似しか得られない数値等式の計算判定は `UNKNOWN` を維持する。

`proof plan --knowledge mirp/knowledge/usm_math_v0_1_1/catalogue/scientific_ir_views.json` で三角恒等式と `ln(exp(x))=x` の型付き検索ビューを使える。検索結果は証明候補として表示する。

## 三角関数・指数関数・対数関数の微分

既存の `\frac{d}{dx}{式}` に `sin`、`cos`、`tan`、`exp`、`ln`、`log` を組み合わせられる。例えば `\frac{d}{dx}{\sin(2x)+\ln(x)}` の導関数は `2\cos(2x)+1/x`。微分変数以外の変数には `\mid a=2` のように外側で値を指定できる。

ワークベンチの「微分」入力例で、適用した微分則と導関数を表示する。グラフは実線が元の関数、破線が導関数で、導関数は元の式と導関数の両方を評価できる範囲で描く。

```sh
mathlang algebra '\frac{d}{dx}{\sin(2x)+\ln(x)}'
mathlang algebra '\frac{d}{dx}{\exp(x)\cos(x)}' --format graph --output derivative.html
```

対象は一変数の実数値関数の一階微分。積・商・合成およびべき乗の微分則を適用し、変数を指数に含むべき乗では正の底を使う。記号微分の結果は JSON で `verification.status = "EXACT"`、途中式は `answer.result.steps` を参照する。多項式の微分と積分には既存の有理数計算を使う。

## 三角関数・指数関数・対数関数の積分

`\int{式}\,dx` と `\int_{下限}^{上限}{式}\,dx` で一変数の不定積分と定積分を入力できる。`sin`、`cos`、`tan`、`exp`、`ln`、`log` の引数が `ax+b`（係数は有理数）の場合に対応する。定数・べき乗との和や差、有理定数による乗除、`e^{ax+b}` と正の有理数を底とする指数関数も扱う。

```sh
mathlang algebra '\int_{0}^{\pi}{\sin(x)}\,dx'
mathlang algebra '\int{\ln(x)}\,dx'
mathlang algebra '\int_{0}^{1}{\exp(x)}\,dx' --format graph --output integral.html
```

定積分では有理数、円周率の有理数倍、`e` を端点に使える。例えば `∫₀^π sin(x) dx = 2`、`∫₀¹ exp(x) dx = e−1`。逆順では符号付きの結果を返す。原始関数への端点代入を途中式に表示し、ワークベンチのグラフでは被積分関数と定積分の範囲を示す。定積分は区間全体で被積分関数が定義される場合を扱い、対数の非正の引数や `tan` の極を含む区間には診断を返す。

- **置換積分**。`\int{x exp(x²)}\,dx` は `u=x²`、`du=2x dx` と置いて `exp(x²)/2+C` を求める。`²` は科学関数を含む式で `^{2}` と同じ。`P(x) f(g(x))` で `P` が `g'` の有理定数倍であり、`f` が `exp`、`sin`、`cos`、`tan`、`ln`、`log` の場合に適用する。定積分で `tan` や対数を使う場合、`g` の値域を有理数で囲って区間全体の定義域を確かめる。
- **部分積分**。`\int{x exp(x)}\,dx` は `u=x`、`dv=exp(x) dx` と置き、`(x−1)exp(x)+C` と等価な式を返す。`P(x)` と `exp(ax+b)`、`sin(ax+b)`、`cos(ax+b)` の積を扱い、多項式の次数が下がるまで部分積分を適用する。`e^{ax+b}` も使える。

これらの規則の多項式には、既存の5次までの有理数計算を利用する。ワークベンチの「置換積分」「部分積分」の入力例で置換後の積分式や `u`、`du`、`dv`、`v` を確認できる。適用できる規則がない積や広義積分には診断を返す。

## ブラウザでグラフを表示する

`--format graph` で座標グラフを含む HTML を生成する。保存したファイルを JavaScript が有効なブラウザで開くと、ネット接続なしでグラフを表示・拡大・縮小できる。

```sh
mathlang algebra 'f(t)=\frac{t^{2}}{2}; f(\frac{3}{2})' \
  --format graph --output function.html --quiet
mathlang solve --input-notation dsn '\begin{cases} 2u+v=3 \\ u-v=1 \end{cases}' \
  --format graph --output system.html --quiet
mathlang solve --input-notation dsn 'x^{2}-2=0' \
  --format graph --output quadratic.html --quiet
```

- `algebra` は5次までの多項式と関数を描画する。`f(t)=t^{3}-t` のように関数の定義だけを渡すこともできる。評価を指定すると、既存計算器が検算した関数値を点で示す。
- 2元1次連立方程式では、分母を払った2本の式を描画する。一意解は交点、平行・一致などでは解なし・無限個の解の判定を表示する。
- 二次方程式では標準形の左辺を描画し、既存ソルバーが検算した実数解を横軸上に示す。

点の座標ラベルには厳密値を使い、描画位置には浮動小数の近似値を使う。`--output` は新規 HTML ファイルを作成する。既定では同じ HTML が標準出力にも出る。

## DSN 記法の二次方程式

```sh
mathlang solve --input-notation dsn 'x^{2} - 5x + 6 = 0' --format text
```

```text
x^{2} - 5 \cdot x + 6 = 0
(x - 2) \cdot (x - 3) = 0
x \in \{2, 3\}
```

入力は `=` で区切った一変数 `x` の二次方程式。整数、`+`、`-`、丸括弧、`\cdot`、`^{2}`、`\frac{式}{非零の有理定数}` を使う。`5x` のように整数係数を `x` の直前に置くこともできる。累乗は単項の符号より先に適用されるため、`-x^{2} + 4 = 0` の解は `\{-2, 2\}`、`(-x)^{2} + 4 = 0` の実数解集合は `\varnothing` になる。

`-` で始まる式は `mathlang solve --input-notation dsn -- '-x^{2} + 4 = 0'` のように、オプションの終端を示す `--` の後に渡す。

途中式には認識された標準形と、検算済みの因数分解、または解の公式を使った場合の判別式を表示する。無理数解や非整数の有理数解では、解の公式への代入と簡約済みの厳密な解も表示する。

```text
x^{2} - 2 = 0
D = (0)^{2} - 4 \cdot (1) \cdot (-2) = 8
x = \frac{-b \pm \sqrt{D}}{2 \cdot a} = \frac{0 \pm \sqrt{8}}{2}
x \in \{-\sqrt{2}, \sqrt{2}\}
```

厳密解には既存の解の公式の上限（各整数係数の絶対値10,000、非負の判別式200,000,000）が適用される。`--format json` では整形済みの式を `result.dsn_notation`、ソルバーの判定とトレースを `result.result` で確認できる。非整数解を含む集合は `result.result.exact_answer` に格納され、各根は `(numerator + radical_coefficient \cdot \sqrt{radicand}) / denominator` を表す。

分数を含む式は、有理数の係数で移項し、係数の分母の最小公倍数を掛けて整数係数にする。上記のソルバー上限は変換後の係数に適用される。入力の各辺は最大512トークンで、有理数の途中計算は分子・分母各4096ビットまで。

```sh
mathlang solve --input-notation dsn '\frac{x^{2}}{2}-1=0'
mathlang solve --input-notation dsn '\frac{x^{2}}{2}-1=0' \
  --check-solutions 'x \in \{-\sqrt{2}, \sqrt{2}\}' \
  --within 'x \in [0, 2)'
```

`--check-solutions` は提出した解集合をソルバーが検算した全解と照合する。根の順序、重複、同じ値を表す簡約前の式を許容する。`--within` は全解から指定区間に属する解を厳密比較で抽出する。丸括弧の端点は含まず、角括弧の端点は含む。JSONでは照合結果が `result.solution_check.matches`、区間内の解が `result.interval_solutions` に入る。

## DSN 数式記法の実行計画

| 段階 | 実装 | 検証条件 |
|---|---|---|
| 1 | 有理係数の二次方程式と、分数・根号を含む数値式の入れ子 | 分母を払った式と厳密解が一致する。ゼロ除算と非定数の分母は入力エラーになる |
| 2 | 数値の等値・大小、解集合の再入力、解の区間抽出 | 真偽、解の漏れ、開端点・閉端点、出力を再入力した際の厳密値を検査する |
| 3 | 既存の統計・幾何・物理・量子の計算結果、および型付きの証明目標の表示 | 既存の検算結果を保持し、座標・単位・行列・論理式の出力を検査する |
| 4 | 多変数・高次式・関数・連立方程式のDSN入力 | 変数・関数の宣言、式の優先順位、定義域を仕様化し、対応する実行器に接続する |
| 5 | 総和・微積分・量化式のDSN入力 | 束縛変数の範囲を定める。まず既存の有理係数多項式の微積分とMathIRの量化式を対象にする |

段階1〜5を実装済み。段階4は次節の多項式・関数・2元1次連立方程式を対象とする。段階5の計算範囲と束縛規則は [総和・微積分・量化式](#dsn-記法の総和微積分量化式) を参照。

## DSN 記法の代数式・関数・連立方程式

```sh
mathlang algebra '(t-1)^{5}'
mathlang algebra 'x^{3}\cdot y + z \mid x=2, y=3, z=1'
mathlang algebra 't^{3} + a_{1} \mid a_1=\frac{3}{2}'
mathlang algebra 'f(t)=\frac{t^{5}+1}{2}; f(2)'
mathlang solve --input-notation dsn '\begin{cases} 2u+v=3 \\ u-v=1 \end{cases}'
```

- **多項式と代入**。指数は `^{0}` から `^{5}` までで、多項式の次数は最大5。累乗、単項の符号、掛け算、足し引きの順に解釈する。積には `\cdot` を使い、`2t` のような係数も受け付ける。変数名は半角英字から始まり、続きに半角英数字と `_` を使える。`a_{1}` と `a_1` は同じ名前。`\mid` に続く代入値は有理定数で、代入後に自由変数を1個まで残せる。`\frac{式}{分母}` の分母は代入・簡約後に非零の有理定数である必要がある。`PolyEvaluate` の係数を Rust の有理数計算で検算する。
- **関数**。`f(t)=式` の形で1変数の多項式関数を定義し、`; f(引数)` を付けると評価する。引数は厳密な有理定数。`JFunctionValue` の上限により、既約分数の分子の絶対値と分母は各20まで。定義の係数は `PolyEvaluate`、関数値は `JFunctionValue` を通し、それぞれ独立に検算する。
- **連立方程式**。`\begin{cases} ... \\ ... \end{cases}` に1次方程式を2本書く。変数は式中の名前から決まり、語順を指定する場合や式に現れない変数を宣言する場合は `\mid u,v` を末尾に付ける。名前が `x`、`y` の一方だけ現れる場合や変数が現れない場合は `x,y` を使う。各式の分母を払った整数の係数・定数は絶対値10,000まで。`JSolveSystem` で解を求め、代入と階数の検査で一意解・解なし・無限個を確認する。`algebra` でも同じ記法で実行できる。

多項式計算は、`PolyEvaluate` の最大64ノードと、共通分母・係数の絶対値1,000,000の範囲で実行する。`--format text` は DSN 表記を出力し、`--format json` は `result.answer` に厳密値、`result.verification` に検算結果、`result.trace` に ReasonScript の実行記録を返す。高次式の機能は展開・簡約・代入・関数評価を対象とする。

## DSN 記法の総和・微積分・量化式

```sh
mathlang algebra '\sum_{i=1}^{4}{i^{2}}'
mathlang algebra '\frac{d}{dt}{\frac{t^{5}}{2}-3t^{2}}'
mathlang algebra '\int_0^1 x^{2}\,dx'
mathlang algebra '\int{4t^{3}+\frac{1}{2}}\,dt'
```

- **総和**。`\sum_{i=a}^{b}{式}` の添字 `i` は総和本体で有効。上下限は外側の環境で評価し、整数かつ両端を含む。上限が下限を下回れば空和として `0` を返す。最大4096項、被加数は5次までの有理係数多項式。`PolyEvaluate` で検算した係数を使う逐次和を、整数のべき乗和から独立に検算する。
- **微分・積分**。`\frac{d}{dt}{式}`、`\int_{a}^{b}{式}\,dt`、`\int{式}\,dt` の `t` は本体で有効。定積分の上下限は外側の環境で評価する有理定数で、逆順の積分は符号付き。被微分式は5次、被積分式は4次まで。`PolyDifferentiate` と `PolyIntegrate` の戻り値を厳密な有理数演算で検算し、不定積分には積分定数を表示する。
- **外側の変数**。各演算全体の末尾に `\mid a=1,b=2` のように有理定数を代入できる。束縛名と同じ名前への外側の代入や、未束縛の名前は入力エラーになる。本体の外側には添字や微積分変数の束縛が及ばない。

```sh
printf '%s\n' '\forall x : \mathbb{Z}, \exists y : \mathbb{Z}, {x+1=y}' > goal.dsn
mathlang proof plan goal.dsn --input-notation dsn --format json
mathlang verify goal.dsn --input-notation dsn --output ./evidence/dsn-goal --format json
```

- **量化式**。`\forall x : \mathbb{Z}, P`、`\exists x \in \mathbb{Q}, P` の形で、束縛変数と型を宣言する。型は `\mathbb{N}`、`\mathbb{Z}`、`\mathbb{Q}`、`\mathbb{R}`、`\mathbb{C}`。型を省略した変数、自由変数、同じ有効範囲での名前の再宣言は入力エラーになる。
- **範囲と型**。本体を `{P}` で囲むと閉じ括弧で束縛が終わる。囲まない場合は命題全体または外側のグループの末尾まで有効。`\neg`、`\land`、`\lor`、`\implies` の順に結合が強い。比較には `=`、`\ne`、`<`、`>`、`\le`、`\ge` を使う。比較内の変数は同じ型を持ち、乗除算や順序、ゼロ除算の前提は既存の MathIR の規則に従う。`\mathbb{N}` の減算は0で下限を取る。
- **検証**。型検査を通った命題は `proof plan` の `result.obligation` と `result.lean_statement` に入る。`verify` は既存の Lean 検証と証拠保存を実行し、証明結果は既存の `formal_status` に従う。

### 有限総和を型付きIRとLeanで使う

```sh
printf '%s\n' '\sum_{i=1}^{4}{i^{2}}=30' > sum.dsn
mathlang compute sum.dsn --input-notation dsn --emit-ir --format json
mathlang algebra '\sum_{i=-2}^{1}{i^{2}}' --emit-ir --format json
mathlang verify sum.dsn --input-notation dsn --output sum-evidence --format json
```

総和の等式には、厳密比較の結果 `relation_holds` を返す。証明用IRでは整数の閉区間 `Finset.Icc` 上の有理数和として扱う。添字は被加数だけで束縛され、上下限や等式の右辺には及ばない。外側で量化された整数は上下限に使える。計算実行には上下限と被加数の外側の変数を定数に束縛する必要があり、4096項が上限となる。Knowledge検索では添字名を変更しても同じ式に一致する。

### 一階微分・定積分を型付きIRとLeanで使う

```sh
printf '%s\n' '\frac{d}{dx}{sin(x)}=cos(x)' > derivative.dsn
printf '%s\n' '\int_{0}^{\pi}{sin(x)}\,dx=2' > integral.dsn
mathlang compute integral.dsn --input-notation dsn --emit-ir --format json
mathlang algebra '\frac{d}{dx}{sin(x)}' --emit-ir --format json
mathlang verify derivative.dsn --input-notation dsn --output derivative-evidence --format json
mathlang verify integral.dsn --input-notation dsn --output integral-evidence --format json
```

微分等式は各実数点での `HasDerivAt`、定積分は向き付きの `intervalIntegral` に変換する。等号なしの微分計算からは、求めた導関数を使った証明候補を出力できる。等式の計算で厳密比較が成立しないときは `UNKNOWN` となる。計算結果とは別に、形式証明の成否を `verify` の `formal_status` に記録する。

積分の上下限は積分変数のスコープ外で、入れ替えると符号が反転する。区間内の `tan` の極や対数の非正引数は、端点を逆順にしても拒否する。部分関数の定義域の検査には、閉じた厳密端点と区間内の値域の有理数による包含を使う。

### 計算した原始関数をLeanで検証する

```sh
printf '%s\n' '\int{x e^{x²}}\,dx' > substitution.dsn
printf '%s\n' '\int{x e^x}\,dx' > parts.dsn
mathlang compute substitution.dsn --input-notation dsn --emit-ir --format json
mathlang verify substitution.dsn --input-notation dsn --output substitution-evidence --format json
mathlang verify parts.dsn --input-notation dsn --output parts-evidence --format json
```

不定積分を `--emit-ir` で計算すると、構造化された原始関数 `F` と被積分関数 `f` から `F'=f` の `DerivativeClaim` を作る。`result.proof_request` を単独のJSONに保存し、`mathlang verify FILE` に渡しても同じ証明義務を検証できる。Leanでは原始関数の構文から微分則を組み立て、導関数が元の被積分関数に等しいことを検査する。

対象は両方の式について全実数上で定義域を確認できる原始関数。自動証明は多項式、指数関数、正弦・余弦と、それらの加減乗算・定数による除算を扱う。対数や正接などの式で定義域を確認できない場合は、証明要求の生成を拒否する。積分定数の表示は従来どおりで、証明要求には計算で得た原始関数を使う。

### ベクトル・行列・トレースを型付きIRで使う

```sh
mathlang algebra '\begin{pmatrix}1+i \\ -2\end{pmatrix}' --emit-ir --format json
mathlang algebra '\begin{bmatrix}1 & i \\ 0 & 2\end{bmatrix}^{\dagger}' --emit-ir --format json
printf '%s\n' '\forall A : \mathbb{C}^{2\times3}, \forall B : \mathbb{C}^{3\times2}, {Tr((A\cdot B)^{\dagger})=Tr((A\cdot B)^{\dagger})}' > matrix.dsn
mathlang proof plan matrix.dsn --input-notation dsn --format json
mathlang compute mirp/fixtures/calculation/quantum_density_matrix.json --emit-ir --format json
```

`\mathbb{C}^{n}` は次元付きベクトル、`\mathbb{C}^{m\times n}` は行列の型宣言。寸法には正の整数、または既に量化した自然数を使う。リテラルは複素有理成分の一列 `pmatrix` と長方形 `bmatrix` を受け付ける。成分には整数・分数・`1+i` のような複素数を使える。各辺は最大32。行列積は `\cdot` または `*`、共役転置は `^{\dagger}` または `†`、トレースは `Tr(...)` または `\operatorname{Tr}(...)` で入力できる。型検査は行列積の内側の次元の一致と、トレース対象が正方行列であることを確認する。

JSONの量子計算が密度行列を返すとき、`--emit-ir` はその成分を含む `Tr(ρ)=1` の証明要求を `result.proof_request` に追加する。このオブジェクトを単独のJSONに保存し、`mathlang verify FILE` に渡せばLeanで検証できる。証明義務には具体的な行列成分を保存し、Leanが対角成分からトレースを計算する。

## pipeline：DSN経路 → Lean

段階1は各件について、MathIRとしてのデコード → 義務の検証と型検査 → 指定Knowledgeによる `dsn::plan` → `lean::translate` の順に実行する。1つでも失敗すれば `dsn_computable=false` となり、`blocked_at`（`ir_decode`/`validate`/`dsn_plan`/`lean_translate`）と理由を記録する。段階1は証明を行わない。

段階2は `dsn_computable=true` の件だけを対象にLeanを実行する。

| `--lean-isolation` | 動作 | 結果の扱い |
|---|---|---|
| `auto`（既定） | `sandbox-exec` があれば `sealed`、なければLinuxで `linux-unsealed` | — |
| `sealed` | 既存runner（macOS `sandbox-exec`）。`verify` と同じVerificationEvidenceを作成し `registry/` に保存 | `formal_status` にPROVED/REFUTED等 |
| `linux-unsealed` | 新しいuser/network/mount名前空間（`unshare -rnm`）。ネットワーク遮断、staging以外の全マウントを読み取り専用化。子プロセス起動の禁止は無し | `build_check` にkernelの結果。**Evidenceにはならず `formal_status` は常にUNKNOWN** |
| `skip` | 段階1のみ | — |

`linux-unsealed` のkernel判定は封印経路と同じ `assess_kernel`（終了コード、`Generated.target` の公理監査、許可公理は `propext`/`Classical.choice`/`Quot.sound` のみ）。staging以外に書き込み可能なマウントが残った場合は判定を出さずERRORとする。

出力先（新規ディレクトリ）: `stage1_results.json`、`stage2_results.json`、`summary.json`、`lean/<n>-<id>/`（生成Leanとkernel記録）、`environment.json`（Knowledgeの出所・revision、隔離方式）、`source_manifest.json`、`artifact_manifest.json`。sealedの場合は `registry/` にEvidence。

Leanの依存は `verification/lean/.lake/packages`（manifest固定のrevision）を使う。

### Knowledge定理による証明

段階1は、DSN計画が検索したKnowledgeのうち、`activation_metadata.formal_status=KERNEL_CHECKED` で、定理名（`formal_statement.constant`）と `formal/` 配下のソース（`formal_source.bundle_path`）を持ち、そのsha256がunit記録とパックの `package_manifest.json` の両方に一致するものを `knowledge_proofs` に記録する。条件を満たさない候補は `knowledge_proof_rejections` に理由を残す。パックは `--knowledge` のカタログを含むディレクトリ（`package_manifest.json` と `formal/` を持つ）から特定する。

段階2は、要求された証明手順の結果がPROVED/REFUTEDでなく、反証要求でもない場合に限り、`knowledge_proofs` を順に試す。生成Leanは `public import <module>` と `exact <constant>` だけで、名前は検査済みの識別子に限る。runnerは対象モジュールとパック内のimport閉包をmanifestのハッシュと照合し、隔離したstaging内でソースからコンパイルする（ビルド済みoleanは信頼しない）。Knowledgeモジュール自体がコンパイルできない場合はERRORで、生成証明の判定にはしない。Knowledgeモジュールと、それをimportする生成モジュールはLeanのメモリ閾値を1900 MiBとする（USMパックは `Mathlib.Tactic` 全体をimportし、実測約1.9 GiB）。RSS 2 GiB・300秒の上限は全モジュール共通で変わらない。1件あたり約70秒かかる。すべての試行は `attempts`、成功したKnowledgeは `proved_by_knowledge` に記録する。sealedでは各試行がEvidenceになり、Evidence照合は記録された証明手順（パックmanifestのハッシュを含む）から翻訳を再構築する。

Knowledge検索は、`conclusion` が型付きMathExpr IRのJSONであるunitだけを対象とする。目標と結論をそれぞれ `ir::normalized` で正規化し、束縛変数名を束縛の深さで置き換えて構造比較する（α同値は一致、自由変数名・束縛順序・型が違えば不一致）。JSONの空白やキー順の差は影響しない。
legacyの29件は `validated result of ...` という説明文の操作RULEで、数式目標の検索キーにはならない。Lean精緻化命題の記録（`Lean4.ElaboratedProposition.v1`）も検索キーではない。検索一致は候補であり、formal_statusは常にUNKNOWNのまま。PROVEDはLean kernelのEvidenceだけが与える。

比較では実行環境が与えられないため、条件一致でもCONDITIONALLY_COMPARABLE、条件差はNOT_COMPARABLE。
環境比較と数学的同値性はUNKNOWN。COMPARABLEへの自動昇格や証明数の順位付けをしない。
Evidence参照はモデルファイルからの相対パス。hash照合は真正性の独立証明ではない。

verifyは新規出力先のみ。既定は設定の `evidence.directory/<run-id>`。
`configuration.json`、`environment.json`（バイナリhashを含む）、`source_manifest.json`、`commands.json`、義務、結果、kernelログ、registry、artifact manifestを保存する。
失敗時は可能な範囲で `failure.json` と部分Evidenceを保存する。集合検証のformal_statusはnullで、個々の結果を参照する。
単体はPROVED/REFUTED/UNKNOWN/ERROR。正常に完了したREFUTED/UNKNOWNは終了0。

設定は明示CLI > `--config` > カレントの `mathlang.toml` > 既定値。
既存runner固定のRSS=2048 MiB、timeout=300秒、parallelism=1以外の指定は終了4。小さい値も黙って無視しない。
solve・compute外部プロセス群も300秒、doctorの各probeは30秒で停止する。
出力/Evidenceパスのsymlinkおよび `..` を拒否する。macOSの `/tmp`・`/var` 等のsymlinkは `/private/tmp`・`/private/var` 等の実パスを指定する。
