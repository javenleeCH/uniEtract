# ux CLI 设计（0.6.0 实现状态）

> 本文描述当前代码的实际设计，是定稿说明而非提案。用户手册与 Agent 契约见 `README.md` 和 `ux --help`；变更记录与版本路线见 `CHANGELOG.md`；结构化路径匹配的独立设计见 `docs/path-spec-design.md`。

## 1. 产品定义

`ux` 是一个本地、单进程、串行的信息抽取 CLI，面向软件开发者、CI 脚本与 AI Agent。它把 jq、XPath、正则等能力放进**同一条记录流**，由一条管道表达式组合，而不是拆成多个子命令。

- **唯一稳定契约是 CLI**。crate `uniextract` 的 `pub` 项（`cli`、`run`、`parse_pipeline`）仅用于内部分层与集成测试；不承诺稳定的库 API，也不发布库文档。
- 输入来自文件、目录、glob、结构化路径匹配或 stdin；输出默认 JSONL。
- 设计取舍是「宁可吵，不可骗」：错误必须可观测，限制触顶必须报错而非静默截断，stdout 只承载数据。

### 能力边界

| 不做 | 原因 |
|---|---|
| 网络访问 / 远程数据源 | 单进程本地工具，输入集必须可预演 |
| 并发与并行调度 | 保证输出顺序字节级稳定、诊断可定位 |
| 稳定库 API / SDK | 契约面收敛到 CLI，避免内部重构破坏调用方 |
| 完整 jq / XPath 1.0 兼容 | 只保证实测过的函数、轴与语法 |
| schema 校验、join、跨文件关联 | 单记录流模型，不做关系运算 |
| captures 参与求值 | captures 是来源元数据，不是记录字段 |
| 结果排序 / 提取提示（hint） | 默认排序由输入发现顺序决定；`--sort-by` 可按 captures 显式排序；提示会引入隐式行为 |
| 跨段通配与自动 `**` 追加 | 路径匹配必须显式，避免意外遍历 |

## 2. 版本与技术基线

| 项 | 值 |
|---|---|
| crate / 二进制 | `uniextract` / `ux` |
| `Cargo.toml` version | `0.6.0`（由 `v0.6.0` tag 发版；`Cargo.lock` 与 `ux --version` 同步） |
| edition / MSRV | `2024` / Rust `1.100`（工具链钉住 1.100.1） |
| 依赖锁定 | `Cargo.lock` 与 `fuzz/Cargo.lock`，CI 全量 `--locked` |
| 许可 | MIT |

关键依赖与职责：

| 依赖 | 用途 |
|---|---|
| `clap` / `clap_complete` | 参数解析、校验、5 种 shell 补全 |
| `pest` / `pest_derive` + `dsl.pest` | 管道结构扫描 |
| `jaq-core` / `jaq-json` / `jaq-std` | `jq` 阶段求值 |
| `sxd-document` / `sxd-xpath` / `sxd_html` | XML / HTML 解析与 XPath |
| `regex` | `re`、`split` 阶段与路径 spec 片段 |
| `serde_json`（`arbitrary_precision`）、`serde_yaml_ng`、`toml`、`csv` | 10 种输入格式的归一化 |
| `encoding_rs` | 非 UTF-8 转码 |
| `glob` / `walkdir` | 路径参数 glob 与目录递归 |
| `nucleo-matcher` | `--fuzzy` 路径过滤 |
| `thiserror` | `AppError` 派生 |

## 3. 模块结构

`src/lib.rs` 只把 `cli` 与 `argsfile` 声明为 `pub mod`（后者供 `main.rs` 在解析前调用），其余模块均为 crate 内私有。

| 模块 | 职责 |
|---|---|
| `main.rs` | 进程入口：`--args-file` 展开（解析之前）、`--completions` 短路、旧参数名（`-f` / `-O`）的指路报错、注入 TTY 状态、JSON 模式安装空 panic hook |
| `argsfile.rs` | `--args-file PATH`：把文件里的行原位替换成参数（一行一个、`#` 注释、UTF-8 或带 BOM 的 UTF-16、不嵌套、裸 `--` 之后不展开），让参数不经过任何 shell 的引号规则 |
| `lib.rs` | `run()` / `run_inner()` 编排、`catch_unwind` 兜底、`--list` 短路、诊断收口 |
| `cli.rs` | `Cli` 参数定义（`--input-format` / `--output-format` / `--csv-columns` / `--key-order`，无短名）、`ValueEnum`、`validate()`、长帮助文本、`retired_flag_hint()` |
| `error.rs` | `AppError` / `ErrorCode` / `diagnostic()` 结构化字段；`Output`（表格形状错误）按 `eval` 上报，与 `Limit` 一样 `is_fatal()` |
| `diagnostic.rs` | `Reporter`：stderr 单行诊断、文本/JSON 双格式、`--quiet` 只压非结果影响 warning；与输入有关的 warning 在 JSON 里带 `path` |
| `dsl.rs` + `dsl.pest` | 管道解析：grammar 管结构，Rust 侧管阶段名与字面量 |
| `stage/{jq,xpath,regex,mod}.rs` | 9 阶段的具体实现 |
| `engine.rs` | `Pipeline` / `Relay`：阶段间统一数据模型传递 |
| `model.rs` | `Item`、`Origin`（含 `captures`）、`ItemSink`、`slash_normalize`（对外路径统一正斜杠） |
| `types.rs` | `Limits`：体积与结果数上限 |
| `markup.rs` | XML / HTML 容错树、命名空间绑定 |
| `discover.rs` | 路径参数展开、默认忽略表、fuzzy / exclude / path-regex 过滤、`--root` 锚定、`Input` |
| `pathspec.rs` | `--path-spec` 编译与段级 frontier 遍历（见 `docs/path-spec-design.md`）、`--sort-by` 排序 |
| `source.rs` | 输入源打开、BOM / 编码探测、转码、二进制检测、体积限流 |
| `input.rs` | 按格式切成记录流，附加 `Origin` 溯源 |
| `output.rs` | `--output-format jsonl/text/json/csv/tsv`：三态值输出加两种表格输出；`--key-order` 让 JSON 结果的顶层对象先写列出的键（只在指定时走这条路径，默认编码不变）（对象成行、首记录或 `--csv-columns` 定表头、RFC 4180 转义、LF、无 BOM；`--with-source` 时最前面加来源列；`--key-order` 让 JSON 结果先写列出的键，只在指定时走这条路径，默认编码不变）；`--max-results` 触顶即停、表格形状错误即停、`abandon()` |

## 4. 执行模型

```
main → --args-file 展开 → Cli::parse → run(cli, stdin, stdout, stderr)
     → Reporter::new(stderr, error_format, quiet)
     → catch_unwind(AssertUnwindSafe(run_inner))
```

`run_inner` 的顺序固定：

1. `Cli::validate()`：参数互斥、stdin 边界、`--path-spec` 预编译。非法 spec 在任何目录被打开之前返回 `Usage(2)`。
2. `--completions` 已由 `main.rs` 短路；`--list` 在此输出输入集 JSONL 后立即返回。
3. `discover()`（或 `pathspec::discover()`）得到输入列表，按归一化相对路径字典序串行处理。
4. `parse_pipeline()` 编译为 `Vec<StageSpec>`，由 `Pipeline` / `Relay` 逐阶段传递统一 `Item`。
5. 每个输入经 `InputSource` → `process_source` → `OutputSink`；`Eval` 错误携带 `Origin`（`path` / `line` / `record` / `stage`）。
6. `--with-source` 把 `Origin` 包进输出；`max_results` 触顶抛 `Limit`，csv/tsv 的表格形状错误抛 `Output`，两者都让整个运行立即停止；`--output-format json` 调用 `abandon()` 丢弃未完成的聚合数组。

**9 个阶段**（`dsl.rs::StageSpec`）：`jq` / `xpath` / `re` / `text` / `attr` / `split` / `slurp` / `captures` / `check`。`slurp()` 与 `--output-format json` 会在写第一个字节前缓存全部结果；默认 64 KiB 批量写，`--line-buffered` 或 TTY 时逐条 flush。

**panic 收敛**：`catch_unwind` 无条件把主线程 unwind panic 转成 `runtime(1)` 结构化诊断；`--error-format json` 额外安装空 panic hook 保证 stderr 纯净。库直调 `run()` 同样收敛，但不继承进程级 hook。

**限制**：`--max-input-size`（默认 256MiB，转码前按原始字节限流）、`--max-record-size`（默认 8MiB）、`--max-results`（0 = 不限）。`0` 表示对应上限关闭。

## 5. Agent 契约

| 关注点 | 契约 |
|---|---|
| stdout | 只承载数据；`--output-format jsonl` 每行紧凑 JSON，`--output-format json` 单个数组，`--output-format text` 原样文本；`--list` 输出输入清单 JSONL |
| stderr | 每条诊断一行；`--error-format json` 时每行都是可解析 JSON；`--quiet` 只压**非结果影响** warning，错误必出，结果影响 warning（`category:"result_set"`）照出 |
| 退出码 | `0` 成功（含零匹配）、`1` 运行期错误、`2` 参数/编译错误 |
| 顺序 | 文件字典序串行；`--list` 顺序与实际处理顺序一致；多次调用字节级稳定 |
| 挂起防护 | 无路径默认读 stdin；stdin 是终端且未显式给 `-` 时返回 `Usage(2)`；`--no-stdin` 彻底禁用 |
| 诊断字段 | `code` / `message` / `exit_code` 恒存在；`eval` 追加 `stage` / `path` / `line` / `record`；字段只追加不重命名 |

`ErrorCode` 取值与退出码：

| `code` | 含义 | 退出码 |
|---|---|---|
| `query` | 管道语法 / 阶段编译失败 | 2 |
| `usage` | 参数非法或互斥 | 2 |
| `eval` | 求值阶段失败；csv/tsv 的表格形状错误也在这里（`stage` 为 `csv` / `tsv`，立即停止整个运行） | 1 |
| `runtime` | 运行期错误（含收敛后的 panic） | 1 |
| `limit_exceeded` | 结果数触顶 | 1 |
| `no_match` | `--require-match` 下没有任何结果（`--list` 清单为空同样适用） | 1 |
| `io` | IO 错误 | 1 |
| `warning` | 非致命告警 | 0 |

`--require-match` 把「没有任何结果」变成 `no_match(1)`，不区分是输入集为空还是流水线没有产出；它是管道场景下唯一能把「上游什么都没写」变成失败的手段，因为上游提前退出在 `ux` 这边只是 EOF。

**BrokenPipe（0.4.0 行为）**：判定按 **I/O 方向**。**输出侧** `AppError::Io(BrokenPipe)` 视为正常终止（退出 0、不写诊断，例 `| head` 提前关闭）；**输入侧**的读操作一旦报错就包装为 `Runtime` 并输出 `runtime(1)` 诊断（上游提前退出只是关闭管道，表现为 EOF 而非读错误：已读到的完整记录照常处理，退出 0）。`source.rs` 的 `fill_buf` 与 `input.rs` 的逐行 `read_until` 均显式 `map_err` 为 `Runtime`，与整文档读一致，因此输入侧不再有「裸 `Io` 被误判为输出侧成功」的路径。

`--list`（别名 `--dry-run`）不打开文件、不需要 `-e`；`--completions` 支持 bash / zsh / fish / powershell / elvish；`--quiet` 的别名为 `--silent`。

## 6. 输入与输出

**格式**（`InputFormat`）：`auto` / `json` / `jsonl` / `yaml` / `toml` / `xml` / `html` / `text` / `csv` / `tsv`。`--input-format auto` 依赖扩展名；无扩展名的 JSONL 需显式 `--input-format jsonl`。`TextMode` 为 `lines`（默认）或 `raw`。

**编码**（`Encoding`）：`utf-8` / `utf-16le` / `utf-16be` / `gbk` / `gb18030` / `auto`。BOM 探测与非 UTF-8 转码在 `source.rs`；转码前原始字节受 `--max-input-size` 限制，转码后不再二次判拒以避免解码膨胀误伤。二进制输入默认跳过并告警，`--force-text` 可绕过。

**输入发现**：路径参数支持文件、目录、glob 与 `-`；默认忽略表为 `.git` / `.hg` / `.svn` / `target` / `node_modules` / `.venv` / `__pycache__` / `.trae`；`--no-default-ignore` 关闭，`--exclude` 追加排除 glob，`--fuzzy` 做路径模糊过滤，`--max-depth` 限制递归深度，`--strict` 让首个文件错误即停。`--path-spec` 与位置参数互斥，且 `--max-depth` 在该模式下输出一条忽略告警。`--path-regex` 对归一化相对路径做后置正则过滤（可重复、全匹配，不剪枝）；`--root` 设定发现基准目录，位置参数与 `--path-spec` 共用；`--path-spec` 的结果可用 `--sort-by CAPTURE[:num]` 按捕获排序。发现的文件被 `--fuzzy`/`--path-regex` 全部滤掉时输出结果影响型告警 `no input files left after --fuzzy/--path-regex filtering`，不再静默退出。三条空结果告警（另两条是 `no input files matched` 与 `processed N file(s), 0 results`）的末尾由 `Cli::empty_result_hint()` 写明补救办法 `--require-match`；已经指定该参数时省略，不重复提示。

**输出**：`OutputSink` 承载五种格式；`--output-format json` 遇 `max_results` 触顶时 `abandon()` 保证不吐残缺数组；`--compact` 关闭 pretty printing。csv/tsv 是流式的：表头来自 `--csv-columns` 或首条记录的键，记录多出表头以外的键、或不是对象，就报 `Output` 错误并停止，绝不静默少一列。

## 7. 测试与门禁

Rust 测试共 **268 项**：

| 位置 | 项数 | 覆盖 |
|---|---|---|
| `src/*` 内嵌单测 | 129 | 各模块单元行为，含 `pathspec.rs` 12 项（其中一项是生成式 spec 的随机测试） |
| `tests/agent.rs` | 28 | Agent 契约：诊断、quiet、list、no-stdin、completions、TTY、帮助文本、零匹配汇总、`--list` format、`--require-match`、warning 的 `path` |
| `tests/cli.rs` | 64 | 端到端管道、格式、错误码、编码、path-regex/root、后置过滤告警、check()、`--help` 文案、真实 stdin 管道、格式误判提示、`--require-match`、尺寸上限边界、CSV/TSV 表头、重复 `--ns`、过滤组合、`--skip-incompatible`、多行正则、csv/tsv 输出（表头、`--csv-columns`、多出的键即停、非对象、`--with-source` 的来源列与键名冲突）、`tostring()` 的旧名、旧参数名的指路报错 |
| `tests/jq_compat.rs` | 7 | jq 兼容性：核心过滤、README 对照表里的支持与不支持清单、`from_entries` 的键名口径、`debug`/`stderr` 无输出 |
| `tests/lib_run.rs` | 6 | 库直调 `run()`：stdout 纯净、BrokenPipe 方向区分、usage、panic 收敛 |
| `tests/pathspec.rs` | 11 | `--path-spec` CLI 端到端、`captures()` 注入、`--sort-by`、`--root` 锚定 |
| `tests/pathspec_scenario.rs` | 8 | NativeHeap 12 夹具的 8 项场景断言 |
| `tests/snapshot.rs` | 15 | 逐字节快照：stdout 与 stderr 同 `tests/snapshots/` 下提交的文件比较（`--output-format json` 排版与键序、`--with-source`、raw 与 `split()`、`--list`、结构化 warning、格式提示、`--require-match`、csv/tsv 表格与表格形状诊断、长帮助）；`UX_BLESS=1` 重新生成 |

工程门禁：

- `sample/smoke.py` 54 条冒烟；`sample/export_cases.py --check` 保证 `sample/CASES.md` 与用例同步。
- `perf/bench.py`：在确定性输入上端到端测量 release 二进制，10 个场景各取 5 次中最好的一次。记录按「版本@来源」存放在 `perf/results/`，汇总表是 `docs/performance.md`；`--check` 保证汇总表与记录一致（CI），`--compare` 对比两份记录并在两边机器不同时提示，`--baseline` 在同一台机器上交替测量两个二进制，是判断一次改动快慢的可靠办法。
- `.github/workflows/performance.yml`：每个提交完整测量一次，普通提交由推送触发，已打 tag 的提交由 tag 的推送触发（master 那一次会跳过，避免同一个提交测两遍）。它在同一个任务里构建上一个版本与当前版本，用 `--baseline` 交替运行两者，当前版本慢超过 20% 即失败——共享的 CI 机器每次快慢不同，只有同机交替测得的差值才可信。打 tag 时（或手动指定一个 tag 时）把记录以来源 `github-ubuntu-latest` 提交回 master，每个版本一条，使各版本之间可以互相比较。CI verify 里另用小规模输入确认脚本在 Linux 和 Windows 上都能运行。
- `.github/scripts/check_contract_docs.py`：断言必需文件存在、扫描过期契约文案、校验 12 个 NativeHeap 夹具。
- `.github/scripts/check_test_count.py`：让 cargo 报出全部测试可执行文件，逐个 `--list` 取数量，按位置与上表逐行对账；脚本里不写死任何数字，`--write` 刷新上表，`--selftest` 离线自检解析逻辑。
- `.github/scripts/check_skill_zip.py`：校验 `dist/ux-extract.zip` 与 `.agents/skills/ux-extract/` 逐文件（名称与 sha256）一致；`--write` 确定性地重建。
- `.github/scripts/check_fuzz_manifest.py`：`cargo metadata --manifest-path fuzz/Cargo.toml --locked --format-version 1`。
- `.github/workflows/ci.yml`：只在 master 的推送和 PR 上运行，tag 的推送不重复运行（tag 指向的提交在 master 上已经测过）。双 OS `verify`（fmt / clippy `-D warnings` / test / 测试表对账及其解析自检 / release / smoke / 性能脚本冒烟与汇总表校验 / Python 门禁与反馈脚本自检）与 Rust 1.100 `msrv` job；工具链固定为 1.100.1，避免 `-D warnings` 被新 lint 破坏；无 `python -c` 内联，bash 与 pwsh 行为一致。
- `.github/workflows/fuzz.yml`：用 libFuzzer 各跑 60 秒 `dsl_split` 与 `pathspec_compile`。需要 nightly 和 sanitizer 构建，所以只在 `src/`、`fuzz/` 或依赖清单变化时、手动触发或每周定时运行；两个解析器的确定性随机测试则在每次 `cargo test` 里执行。

## 8. 生效的架构决策

| # | 决定 | 理由 |
|---|---|---|
| A1 | CLI 是唯一稳定契约，库接口不公共化 | 内部模块可自由重构，调用方不被 `pub` 面绑死 |
| A2 | 9 阶段共用单记录流与统一 `Item` | 组合能力来自管道，而非子命令矩阵 |
| A3 | 结构化诊断 + 0/1/2 退出码 | Agent / CI 可基于 `code` 分支重试，不解析人类文案 |
| A4 | `catch_unwind` 无条件收敛 + JSON 模式空 panic hook | 进程级保证 stderr 纯净与退出码稳定 |
| A5 | 限制触顶即停，`--output-format json` 失败时 `abandon()` | 不输出误导性的部分聚合 |
| A6 | 非 UTF-8 转码前按原始字节限流 | 避免无界 `read_to_end` 与解码膨胀二次误拒 |
| A7 | `--list` 与正常运行共用 `validate()` | 预演与实跑看到同一套输入集与错误 |
| A8 | MSRV 固定 1.100，两份 lock 全 `--locked` | 可复现构建，MSRV 由 CI 独立把关 |
| A9 | 文档分散为 README / CHANGELOG / `--help` / `docs/` 两份设计，由 CI 门禁防止漂移 | 每份文档有明确读者与职责，交叉引用可机器校验 |

## 9. 文档索引

| 文档 | 读者 | 内容 |
|---|---|---|
| `README.md` | 用户 / Agent | 安装、用法、稳定契约、能力边界、0.4.0 时间表 |
| `CHANGELOG.md` | 维护者 / 升级方 | 版本变更、破坏性变更、迁移表 |
| `ux --help` | 只看命令行的用户 | STAGES、AGENT CONTRACT、PATH SPEC、ROADMAP、EXAMPLES |
| `docs/cli-design.md` | 维护者 | 本文：当前实现的设计与生效决策 |
| `docs/path-spec-design.md` | 维护者 | 结构化路径匹配的语法、编译、剪枝与夹具 |
