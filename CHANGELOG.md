# Changelog

## Unreleased

### 新增

- **新增（`--args-file`）**：参数可以写进文件，由 `ux` 自己读取，shell 只经手一个路径，引号、反斜杠、`@` 都不再经过任何 shell 的解释：`ux --args-file job.args`。文件一行一个参数、原样读取，空行与 `#` 开头的行忽略，UTF-8（可带 BOM）或带 BOM 的 UTF-16；在原位展开，可与命令行上的其他参数混用（同一选项重复会报错，不会覆盖），不能嵌套，裸 `--` 之后不展开；文件读不到或编码不对是 `Usage(2)`，在读取输入前报出。直接在命令行上写时各 shell 的规则（Windows PowerShell 5.1 要把 `"` 写成 `\"`，cmd.exe 下含 `"` 的 `-e` 基本写不对，Git Bash 会改写 `//a`）写进了 README 和 `--help`。skill 把参数文件作为推荐的执行方式（工作流第 4 步给出范式，配方页给出转换规则，排障里从「引号被 shell 改坏」的症状直达解法），`ux_probe.py` 的报告新增 `args_file` 字段，并对支持它的二进制实跑一次。来源：issue #6 的讨论。

### 变更

- **带捕获组的 `re()` 后面接不了 `re` / `split`，现在在编译期就报错**：`re()` 有没有捕获组决定它产出对象还是文本，这一点只看模式就知道。此前 `re(r"(?<x>a)") | re(r"b")` 要等第一条记录到达才以 `eval(1)` 失败；现在在读取输入前返回 `query(2)`，报错写明 ``stage 1 `re` can only produce Data, but stage 2 `re` requires Text``。没有捕获组的 `re()` 产出文本，后面的 `re` / `split` 照常可用。
- **`re()` 收到非文本时的报错说明实际拿到的类型**：此前一律是 `re accepts text only; use tostring() first`，照做的人会发现 `tostring()` 给出的是整个对象的紧凑 JSON，带锚点的正则匹配不上，然后静默零结果。现在写明拿到的是 Data 对象、数组、数字还是 null，说明 `tostring()` 对对象和数组的效果，并提示用 `jq(.field)` 取出字符串再匹配。来源：issue #6。

### 工程

- **工具链与 MSRV 升到 Rust 1.100.1**：`rust-toolchain.toml`、`Cargo.toml` 的 `rust-version`（1.100）和 CI / Performance / Release 三个 workflow 的 `dtolnay/rust-toolchain` 钉版一起升级。新 clippy 的 `collapsible_if` 在 `lib.rs` 与 `pathspec.rs` 各报一处嵌套 `if`，改用 let 链折叠；rustfmt 无格式差异，`Cargo.lock` 未变，全部测试通过。
- **去掉重复的 CI 运行**：此前提交推到 master 之后再推它的 tag，同一个提交会让 CI 和 Performance 各运行两次。现在 CI 只在 master 的推送和 PR 上运行；Performance 在提交已经打了 tag 时跳过 master 那一次，由 tag 的推送触发的那一次负责测量和记录。每个提交仍然完整测量一次。

## 0.6.0 — 2026-12-03

### 新增

- **新增（性能记录）**：`perf/bench.py` 在确定性输入上端到端测量 release 二进制，覆盖 10 个场景（JSON 进出、两次阶段转换、重组、过滤、CSV 输出、来源包装、`slurp()` 聚合、文本正则、CSV 解析、目录发现），每个场景取 5 次中最好的一次。记录按「版本@来源」保存在 `perf/results/`，汇总表是 `docs/performance.md`，由 CI 保证不过期。
- **新增（GitHub Actions 上的性能测试）**：`.github/workflows/performance.yml` 在每次推送、PR 和打 tag 时完整测量。CI 机器每次的快慢差别很大，单次的数字说明不了改动的影响，所以它在同一个任务里构建上一个版本与当前版本，让两个二进制交替运行；当前版本慢超过 20% 时失败。打 tag 时把记录以来源 `github-ubuntu-latest` 提交回 master，每个版本一条，因此各版本之间可以直接比较；也可手动指定一个已有的 tag 补录。本机测得的记录以来源 `local` 区分存放，与 CI 的记录不混在一起。仓库里此前没有任何性能测试。

- **新增（`--key-order`）**：JSON 和 JSONL 输出默认把对象键按字典序排列，这一点保持不变（让它像 jq 那样保留书写顺序的方案会让吞吐量下降一成以上，实测后放弃）。需要别的顺序时，`--key-order id,name` 把列出的键按给定顺序排在每条结果的最前，其余键仍按字典序跟在后面，嵌套对象不受影响；聚合成数组的输出同样适用。参数只在指定时生效：不传时走原来的输出路径，同机交替对比 10 个场景，差值都在测量波动范围内。与 `--with-source` 同用、或用于表格输出（表格请用 `--csv-columns`）时返回 `Usage(2)`。

- **文档（下载与安装）**：README 里 Agent Skill 的「下载」「安装」「验证与触发」三节合并为一个代码块，写明下载什么、地址、校验、安装和验证，可以整块复制给 Agent 执行；不再指定下载工具，所以 Windows、Linux、macOS 共用同一份，并且包含了 `ux` 预编译包的下载地址。同时修正了反馈命令里的路径：Windows PowerShell 不会为外部程序展开 `~`，改为 `$HOME`。

### 变更

- **空结果的警告写出补救办法**：`no input files matched`、`no input files left after --fuzzy/--path-regex filtering`、`processed N file(s), 0 results` 三条警告的末尾现在都会写明 `add --require-match to make an empty result fail`。此前空结果返回 0，警告里又没有行动指引，在 CI 里看起来和成功没有区别。退出码的约定不变，空结果是否失败仍然由 `--require-match` 决定。已经指定 `--require-match` 时警告不再重复提示。来源：一位 Agent 用户的反馈，它把「给了空目录却返回 0」当成缺陷上报。

## 0.5.0 — 2026-12-02

### 不兼容改动

> 相对 0.4.1。已经装了旧 skill、或把旧参数写死在脚本里的调用方，升级时需要同步更新。

- **破坏（参数改名）**：`-f` / `--format` 改为 `--input-format`，`-O` / `--output` 改为 `--output-format`，两者都没有短名，旧名不再被接受。动机：`-f` 与 jq 的 `--from-file` 撞车，`-O` 与 sort / curl 的「输出文件」撞车，而 `-f text`、`-O text`、`text()` 让同一个词承担了三种含义。旧写法以退出 2 失败，报错直接写出应改用的参数（`` `-f` was removed; use `--input-format <INPUT_FORMAT>` ``），而不是一句 `unexpected argument`；`--help` 与五种 shell 的补全脚本里只剩新名字。
- **破坏（阶段改名）**：`text()` 改为 `tostring()`（与 jq 的 `tostring` 同名同义）。诊断里的 `stage` 由 `text` 变为 `tostring`，类型错误提示改为 `use tostring() first`。旧名字 `text()` 仍然可以解析，旧管道不会失效，但它不再出现在文档、`--help` 和补全里。
- 作为取值的 `text` 不变：`--input-format text` 按纯文本读，`--output-format text` 原样输出。

### 新增

- **新增（CSV / TSV 输出）**：`--output-format csv` 和 `tsv` 把结果写成表格：一个对象一行，逐行流式输出，可以直接交给 pandas 或 Excel 的导入。规则详见 README「CSV / TSV 输出」，要点：
  - 表头：给了 `--csv-columns a,b,c` 就按它来，列表的顺序就是列的顺序；没给则取第一条记录的键，按字典序。对象的键到达输出端时已经排好序，所以列的顺序只能靠 `--csv-columns` 控制。
  - 列的范围：给了 `--csv-columns` 时，列表以外的键按设计丢弃，缺的键留空；没给时，后面的记录缺键留空，**多出表头以外的键则报错**。
  - 单元格：字符串原样，数字保留精度，`true` / `false` 原样，`null` 与缺失留空，数组与对象写成紧凑 JSON 文本。
  - 转义：RFC 4180，字段含分隔符、引号、CR 或 LF 时加引号，内部的引号写两遍；行尾恒为 LF；UTF-8，无 BOM。Excel 双击打开会把中文读成乱码，需要走「从文本/CSV」导入，pandas 不受影响。
  - 空结果：给了 `--csv-columns` 仍输出表头，下游读到一张空表；没给则什么都不输出。
  - 来源：加 `--with-source` 后，每行最前面自动加 `source_path`（正斜杠；stdin 留空）、`source_line`（`--text-mode raw` 下留空）、`source_record` 三列，用了 `--path-spec` 再加一列 `source_captures`（紧凑 JSON）。顺序固定，`--csv-columns` 只能列数据列（出现 `source_` 开头的名字是 `Usage(2)`）；记录里有和来源列同名的键，按表格形状错误报错并停止。
- **新增（表格形状错误立即停止）**：记录不是对象、或多出表头以外的键时，输出 `code: eval`、`stage: csv` 或 `tsv` 的诊断（带出错记录的 `path` / `line` / `record`），并**立即停止整个运行**，不论是否加了 `--strict`：出错前已经写出的行保留，之后的输入不再读取，退出 1。静默少一列被明确排除在外。
- **新增（`--csv-columns`）**：逗号分隔的列名列表，只对 `--output-format csv` / `tsv` 有效；空列名和重复列名是 `Usage(2)`。
- **新增（警告带结构化路径）**：与某个输入有关的 warning（`empty file`、`assumed GB18030`、`binary input skipped`、`incompatible`、发现遍历失败）在 `--error-format json` 下带 `path` 字段（正斜杠；stdin 为 `null`），与 `eval` 诊断的 `path` 口径一致，Agent 不必再从 `message` 文本里解析路径。文本模式不变。
- **新增（`slurp()` 与 `--with-source` 同用时告警）**：聚合数组只能携带首条记录的来源，此前只写在「已知限制」里；现在两者同用时输出一条 warning（`--quiet` 可压），数据不变。
- **新增（`--require-match`）**：没有任何结果时退出 1，诊断码 `no_match`，不区分原因——没有命中任何文件、stdin 读到 EOF 时一条记录都没有、或流水线没有产出；`--list` 的清单为空同样退出 1。动机：上游命令提前退出只是关闭管道，`ux` 读到的是 EOF 而不是错误，所以 stdin 下的空结果和真零匹配无法区分；这个开关让调用方把「空」直接定义为失败。
- **新增（格式误判提示）**：整文档 JSON 解析失败、而输入里其实是多个 JSON 值时，报错末尾提示 `--input-format jsonl`；JSONL 某一行在结尾处被截断时（典型原因是把一个多行 JSON 文档按 JSONL 读）提示 `--input-format json`。普通的语法错误不加提示。
- **新增（工程）**：
  - `check_test_count.py` 不再写死总数：让 cargo 报出全部测试可执行文件，逐个 `--list` 取数量，与 `docs/cli-design.md` 的测试表逐行对账；`--write` 刷新表格，`--selftest` 离线自检解析逻辑并接入 CI。
  - `check_skill_zip.py --write` 从源码确定性地重建 `dist/ux-extract.zip`（固定排序与时间戳），同样的源码重复打包得到逐字节相同的文件；`INSTALL.md` 里给维护者的打包命令换成这一条。
  - 新增 `.github/workflows/fuzz.yml`，用 libFuzzer 冒烟运行两个 fuzz target（此前只校验清单能解析，从未执行）；`src/pathspec.rs` 新增 5000 条生成式 spec 的随机测试，任何拒绝都是退出 2 且不 panic。
  - `check_release_version.py` 现在还检查 README 与 `INSTALL.md` 里钉住版本的下载链接（`releases/download/v<版本>/`）都指向当前版本，并在每次检查前先跑一遍离线自检；`Cargo.toml` 补上 `repository`；`--help` 的 AGENT CONTRACT 段补上 Git Bash / MSYS2 把 `//a` 改写成路径的提示。
  - 新增 `tests/snapshot.rs`：把 stdout 和 stderr 同 `tests/snapshots/` 下提交的文件逐字节比较（`--output-format json` 的排版与键序、`--with-source`、raw 与 `split()`、`--list` 清单、结构化 warning、格式提示、`--require-match`、长帮助），让「多次调用字节级稳定」有物证；有意改动输出后用 `UX_BLESS=1` 重新生成并审阅 diff。
  - `tests/jq_compat.rs` 从 3 项扩到 7 项：把 README「`jq()` 阶段与 jq 的差异」里的支持与不支持清单固定成测试，依赖升级后若行为变化会在 CI 里暴露。

### 测试

- 补上评审指出的测试缺口：`--path-regex` 多个模式同时生效；zsh、fish、elvish 补全脚本；尺寸上限的边界（恰好等于上限通过，少一字节失败，覆盖全部整文档与逐行格式）；CSV/TSV 记录大小的口径（按字段内容字节计，不含分隔符）与空表头、重复表头；重复 `--ns` 时后一个绑定生效；`--fuzzy` 与 `--exclude` 组合及 `--list` 与实际处理一致；`--skip-incompatible` 接不同输入类型的首阶段（`check()` 不接受节点输入）；`--output-format json` 加 `slurp()` 的嵌套形状改为解析后断言；正则注释（`(?#...)` 不是 regex 语法，会被拒绝；注释用 `(?x)`，可跨行）。
- CSV / TSV 输出与改名的测试：表头取首条记录的键、`--csv-columns` 的投影与顺序、空结果只剩表头、多出的键让整个运行停止且不再读后面的文件（有无 `--strict` 各一次）、非对象被拒并给出整形提示、RFC 4180 转义与大整数保真；`text()` 仍可解析而诊断只写 `tostring`；旧参数名以退出 2 失败并给出新名，`--help` 和五种补全脚本里不再出现旧名。冒烟用例从 45 条增加到 54 条。

### 文档

- **更正（stdin 的 EOF 语义）**：此前 README 与 skill 写「`rc=0` 且输出为空只可能是真零匹配」，属于过度承诺。实测上游命令提前退出只是关闭管道，`ux` 读到的是 EOF 而不是读错误：已读到的完整记录照常处理、退出 0，只有记录在中途被截断才报错。因此 stdin 输入下的空 `rc=0` 仍可能是上游什么都没写就退出了；需要确定性时改用文件输入或 shell 的 `pipefail`。新增两条真实 stdin 管道的集成测试把这一行为固定下来。
- README 快速开始改用 `sample/` 下的真实文件，每条命令都能直接运行并标注实际输出；发布流程删掉并不存在的 `github` remote；skill 的硬规则补上 HTML 隐式 `<tbody>` 与小写折叠；recipes 新增聚合一节（`slurp()` 之后的分组、求和与拍平）。
- README 新增「`jq()` 阶段与 jq 的差异」：基于逐个实测（约 130 个常用表达式）列出参数含义、字符串结果、键序、`infinite`/`nan`、`from_entries`、`debug`/`stderr`、跨记录与退出码九处差异，以及确实不支持的函数清单。此前只有「只保证实测过的函数」一句，既没有说清缺什么，也低估了覆盖面。
- 文档补齐几处此前没写明的行为：`--path-spec` 的 64 段 / 32 捕获上限及其报错文本（`--help` 同步）；`--output-format json` / `--output-format jsonl` 的对象键按字典序输出；`--max-*-size` 恰好等于上限时通过，CSV/TSV 的记录大小只计字段内容；阶段参数可以换行，正则注释用 `(?x)`；SKILL 在没有 Python 时如何跳过预检；README 的工具链说明改为依赖 `rust-toolchain.toml`，不再手写 `+1.88.0`。
- README 新增「CSV / TSV 输出」（规则表与示例）和「从 0.4.x 迁移」（旧名与新名对照）；skill 的契约参考、硬规则、recipes 和排障条目同步了新的参数名、`tostring()` 与表格输出的用法；`--help` 的阶段表、输入输出段和示例同步，并把超长的帮助文本改成可读的常量。

## 0.4.1 — 2026-11-28

### 修复

- **修复（Windows）**：stderr 警告文本里的路径统一为正斜杠（`empty file`、`binary input skipped`、`incompatible`、发现遍历异常），与 `--list`、`source.path` 和诊断 `path` 字段一致。此前同一份输出里数据是 `D:/x`、警告是 `D:\x`。按警告文本匹配路径的脚本需留意。
- **修复（后置过滤全空时不再静默）**：`--fuzzy` 或 `--path-regex` 把发现的文件全部滤掉时，此前 rc=0、stdout 空、stderr 空，与「真的零匹配」无法区分；现在输出结果影响型告警 `no input files left after --fuzzy/--path-regex filtering`，不受 `--quiet` 压制。
- **修复（`--sort-by`）**：`--sort-by` 指向 `--path-spec` 不会产生的捕获名时，此前静默回退为默认顺序；现在在打开任何目录之前返回 `Usage(2)`。
- **修复（`--root` 与 `--path-spec`）**：`--path-spec` 此前忽略 `--root`，始终以当前目录为锚，换目录运行时会静默零匹配；现在以 `--root` 为基准目录。
- **文档**：澄清三处容易误读的行为——`--path-spec` 零匹配输出 `no input files matched`（退出 0），「打开了文件但 0 结果」才输出 `processed N file(s), 0 results`；`re()` 的编号捕获组按 pattern 里左括号的顺序编号，未参与匹配时为 `null`；`--text-mode raw` 是单条记录（`line` 为 `null`），`split()` 片段继承来源记录的 `line`/`record`。另注明 `--max-results` 限制的是输出记录数，不限制流入 `slurp()` 的记录数。

### 测试

- 发布时 Rust 测试共 **182 项**（93 单测 + 23 Agent 契约 + 38 CLI + 3 兼容 + 6 库直调 + 11 pathspec + 8 场景），在 Rust 1.88 下全部通过。

### 反馈闭环

- **新增（Agent 反馈通道）**：skill 新增 `scripts/ux_feedback.py` 与 `references/feedback.md`，`SKILL.md` 要求 Agent 自查（预检、`--help`、契约、`--list`、结构化诊断）后仍无法解释时主动提交报告，不得静默绕过。`--kind bug` 提交 Issue（自动带上 `agent-report` 标签，标签不可用时退回无标签提交），`--kind question` 提交 Q&A Discussion；`search` 查重、`--probe` 附预检 JSON、`--dry-run` 预览。无 `gh` 或无网络时报告写入 `.ux-feedback/outbox/` 并打印提交命令，退出码 `3` 表示「已生成、未提交」。
- **新增（维护侧增量检索）**：`.github/scripts/feedback_inbox.py` 用 `.ux-feedback/state.json` 记录 Issue/Discussion 各自的 `updated_at` 水位，只输出新增或有新回复的条目（评论与重开会刷新 `updated_at`）；`--mark-seen` 推进水位，`--format json` 供脚本消费，`--selftest` 离线自检并接入 CI verify job。
- **增强（一步提交与可诊断性）**：`ux_feedback.py report` 新增 `--raw-body FILE|-`（整段 markdown 作为正文，环境信息自动追加）与 `--body-file -`（stdin）；`--raw-body` 与结构化参数互斥，避免内容被静默丢弃；缺少 `--command/--expected/--actual` 时向 stderr 打警告；`--timeout` 控制单次 `gh` 调用超时（默认 90s）；`search` 增加 `errors` 字段，网络失败不再伪装成「没有重复」；输出重定向时 stdout/stderr 统一 UTF-8，修掉 Windows 控制台/子进程捕获下的中文乱码；outbox 写入失败时回退把报告打印到 stderr。
- **新增（模板与入口文档）**：`.github/ISSUE_TEMPLATE/agent-report.md` + `config.yml`、`.github/DISCUSSION_TEMPLATE/q-a.yml`、`docs/feedback-loop.md`；README 增加「反馈与提问（Agent 优先）」；`.gitignore` 忽略 `.ux-feedback/`；`check_contract_docs.py` 把新增脚本、模板与文档列为必需文件，`dist/ux-extract.zip` 重新打包。

## 0.4.0 — 2026-11-17

### 变更

- Agent skill 从 `.codebuddy/skills/ux-extract/` 迁移到 `.agents/skills/ux-extract/`：`.agents/skills/` 是 [Agent Skills 开放规范](https://agentskills.io)的跨客户端通用目录（用户级 `~/.agents/skills/`、项目级 `<project>/.agents/skills/`），不再绑定单一 Agent。`install.py` 的默认 `--user` / `--project` 目标随之改为 `.agents/skills`；`--target` 仍可装进任意 Agent 原生根目录（如 `~/.claude/skills`）。`README.md` 新增「Agent Skill」安装、验证与卸载说明；`dist/ux-extract.zip` 重新打包。
- `ux-extract.zip` 成为 GitHub Release 固定资产：`package_release.py --collect` 新增 `--extra-file`，Release workflow 发布时把 `dist/ux-extract.zip` 连同校验和一并上传（`SHA256SUMS` 含其条目）。下载地址：`https://github.com/javenleeCH/uniEtract/releases/latest/download/ux-extract.zip`（或 `releases/download/v<版本>/ux-extract.zip` 钉住版本）。
- **修复（Windows）**：`--with-source` 的 `source.path` 改为与 `--list` 一致的正斜杠输出。此前 Windows 上 `--list` 输出 `D:/OH/...` 而 `source.path` 输出 `D:\OH\...`，两个稳定契约输出无法直接对账（`comm` 级联全失配）。新增 `model.rs` 回归测试；Unix 行为不变（文件名含字面 `\` 时与 `--list` 的既有归一化同样处理）。
- **新增（`--path-spec`）**：`re:` 片段内的嵌套命名组（如 `.*(?<ts>\d{8}_\d{6})`）现在与显式占位一并产出捕获。0.3.1 会静默丢弃它们——字段从文件名里拆出来却拿不到，是实测反馈的 P1 问题。跨段同名（含嵌套组与显式占位重名）在打开目录前 `Usage(2)`；嵌套组计入 32 捕获预算；片段内冒号（`\d{2}:\d{2}`）行为不变（本就合法）。
- **新增**：空文件（0 字节、有路径）在打开时输出一条 warning `empty file (no records)`；空 stdin 不警告。此前 35,999 清单 vs 35,998 结果的差 1 只能靠人工对账定位。这是结果影响型告警，**不受 `--quiet` 压制**；`--error-format json` 下带 `"category":"result_set"`。
- **修复（BrokenPipe 方向区分）**：退出码判定从「按错误变体」改为「按 I/O 方向」。**输出侧** `AppError::Io(BrokenPipe)`（例如 `| head` 提前关闭）仍退出 0 且不写诊断；**输入侧**读失败——含上游管道破裂——不再被静默判成功，统一输出 `runtime(1)` 诊断。`source.rs` 的 `fill_buf` 与 `input.rs` 的逐行 `read_until` 显式 `map_err` 为 `Runtime`，消除「输入侧裸 `Io` 被误判为输出侧正常终止」的路径。`tests/lib_run.rs` 的原「输入侧裸 IO BrokenPipe=0」负向用例相应翻转为 `runtime(1)` 断言。
- **工程**：新增 `rust-toolchain.toml` 钉住 1.88.0（含 rustfmt/clippy），本地 `cargo` 命令默认复现 CI 工具链，不再依赖手工 `cargo +1.88.0`.
- **测试**：补 `--encoding gbk`/`gb18030` 显式路径端到端用例。实测确认 `encoding_rs` 把 WHATWG `gbk` 标签映射到同一 gb18030 解码器，二者是功能别名（含 4 字节码点 U+20000），用例把该行为钉死，防止未来依赖升级静默改变二者语义。
- **新增（可观测零匹配）**：当一次运行打开了 ≥1 个文件、无错误、且产出 **0 条结果**时，向 stderr 打一条 warning（`processed N file(s), 0 results`）。此前这是最高频、最难自救的静默失败——Agent 单靠 `rc=0` + 空 stdout 无法区分「真零匹配」与「文件被跳过」。stdin 零匹配保持安静（空管道是正常），退出码仍为 0，stdout 仍只承载数据。这是结果影响型告警，**不受 `--quiet` 压制**。
- **新增（`--list` format 提示）**：`--list` 清单每行追加 `"format"` 字段（仅当格式可从 `-f` 或扩展名确定时）。这是**内容无关**的扩展名提示——`--list` 仍不打开文件；未知扩展名/无扩展名文件省略该字段而不猜测（无扩展名 JSONL 的误判仍需显式 `-f jsonl`）。字段只追加、不重命名，符合稳定契约。
- **新增（captures 显式注入）**：新增第 8 个阶段 `captures()`——把当前条目的 `--path-spec` captures 对象显式注入记录流（opt-in），默认 captures 仍是只读元数据、不隐式参与求值。不用 `--path-spec` 时 `captures()` 产出 `null`。接受任意输入、产出 `Data`。配合 `--with-source` 的 `source.captures` 可让 Agent 在流水线内直接取 `{ts, mins, file}` 等命名捕获。
- **新增（`check(FILTER)` 轻量 schema 断言）**：新增第 9 个阶段 `check(FILTER)`——用 jq 真值逐条断言记录满足 FILTER，通过则**原样传递**记录（不改变记录流），失败为 `eval(1)`。这填补了 Agent/CI「抽得可信」的最后一公里：单条记录的局部 schema 校验（如 `check(.n > 0)`），不涉及跨文件 join/关系运算。
- **新增（`--sort-by CAPTURE[:num]`）**：`--path-spec` 匹配结果可按命名捕获排序（如 `--sort-by mins:num`），修复时间戳/序号目录里 `10min` 排在 `2min` 前、`seq=10` 排在 `seq=9` 前的字典序错序。`CAPTURE` 为字符串比较，`CAPTURE:num` 在两侧均可解析为整数时用数值比较（否则回退字符串）。仅在 `--path-spec` 下可用，并覆盖默认的字典序路径顺序。
- **工程（skill 分发一致性门禁）**：新增 `.github/scripts/check_skill_zip.py`，解包 `dist/ux-extract.zip` 与 `.agents/skills/ux-extract/` 逐文件 sha256 比对（名称集合 + 内容），漂移即失败。接入 `ci.yml` verify job，杜绝「改了 SKILL/references 却忘重打包」把旧 skill 随新版发布。本轮已按当前源重打包 `dist/ux-extract.zip`。
- **工程（pathspec fuzz）**：新增 `fuzz/fuzz_targets/pathspec_compile.rs`，fuzz `pathspec::compile` 的手写词法器/`re:` 片段校验/glob 翻译面（此前仅 `dsl_split` 一个 target）。库暴露 `parse_pathspec` 作为 panic-free 入口。
- **收紧（`--quiet` 语义）**：`--quiet` 现在只压制**非结果影响**的 warning（如 `assumed GB18030`、`--compact only affects -O json`、`duplicate --ns`）。改变结果集的 warning——`no input files matched`、`binary input skipped`、`incompatible`、`empty file`、`processed N file(s), 0 results`、发现遍历异常——**不再受 `--quiet` 压制**，`--error-format json` 下额外带 `"category":"result_set"`。这样依赖退出码的 Agent 也能放心加 `--quiet`，而不会把「文件被跳过/真零匹配」误判为「静默成功」。
- **新增（`--path-regex` / `--root`）**：输入选择新增两个可选入口，与 `--path-spec` **并存不替换**。`--path-regex REGEX` 用正则对归一化相对路径做后置过滤（可重复、全匹配 AND；不剪枝遍历）；`--root DIR` 把相对位置参数重新锚定到 DIR，绝对路径不受影响。二者均与 `--exclude` / `--fuzzy` 组合。选型决策表见 README「输入选择」段。
- 发布时 Rust 测试共 **178 项**（92 单测 + 23 Agent 契约 + 37 CLI + 3 兼容 + 6 库直调 + 9 pathspec + 8 场景）。

## 0.3.1 — 2026-11-15

契约收敛轮。`Cargo.toml` / `Cargo.lock` / `ux --version` 均已对齐 `0.3.1`；由 `v0.3.1` tag 经 GitHub Actions 自动构建并发布 Linux / Windows / macOS 预编译包。抽取语义、默认输出格式与 0/1/2 退出码保持不变。

### 破坏性变更与迁移

| 旧行为（0.3.0） | 新行为（0.3.1） | 迁移 |
|---|---|---|
| MSRV Rust 1.85 | MSRV Rust 1.88，CI 增加 1.88 `--locked` 构建门禁 | 升级工具链；`cargo build --locked` 可复现 |
| `--path-spec` 支持 `time:` / `lit:` / 简写 `{%Y-%m-%d}` / `{\d+}`，并做日历与时钟校验 | 只接受显式 `{name:re:...}` / `{name:glob:...}`；**不做日历或时间校验**，未知 kind 与简写在打开目录前返回 `Usage(2)` | 把日期与时间约束写进 `re:` 片段；例如 `time:%Y-%m-%d` 改为 `re:\d{4}-\d{2}-\d{2}`，需排除 02-30 时自行写更严格的片段 |
| `time:` 捕获附带派生 `ts_fields` 数组 | 不再生成任何派生字段；captures 一律为字符串 | 从 `--with-source` 的 `source.captures.ts` 字符串自行切分，例如 `ux --path-spec ... --with-source -e 'text()' \| jq -r '.source.captures.ts \| split("-") \| .[0]'` 取年份；`ux` 不再生成数组，也不校验日历 |
| 发现阶段 `read_dir` 打开失败、`ReadDir` 单条目失败、`file_type` 失败静默跳过 | 三类异常各输出一条 warning（`kind=read_dir` / `kind=read_dir_entry` / `kind=file_type`），`--quiet` 可压制 | 静默吞错不再成立；按 warning 定位权限或竞态问题 |

### 明确的能力边界

- captures 是**只读字符串元数据**，只出现在 `--list` 与 `--with-source` 的 `source.captures`，**不参与流水线求值**；DSL 无法引用它们。
- `--path-spec` 与位置参数互斥；目录结尾的 spec 不隐式追加 `**`；段级剪枝保证不匹配目录不被进入。
- `slurp()` 与 `-O json` **保留，不废弃**。
- 库接口**不承诺稳定 API、不发布库文档**：`pub` 项（`run` / `parse_pipeline` / `cli`）仅用于内部分层与测试，稳定契约只有 CLI。新增 `tests/lib_run.rs` 用 `uniextract::run()` 直调验证退出码与诊断，不代表对外承诺 API。
- 0.3.1 判定依据错误**变体**而非 I/O 方向：`AppError::Io(BrokenPipe)` 一律为 0（含输入侧首次 `fill_buf` 与逐行 `read_until` 的裸 IO 错误），`Runtime(String)` 包裹的读错误为 `runtime(1)`。本轮**不改** `source.rs` / `output.rs` / `lib.rs` / `main.rs` 代码，按输入/输出侧区分不属于 0.3.1 契约（已于 0.4.0 修复，见上方变更）。
- `catch_unwind` **无条件**收敛主线程 unwind panic；`--error-format json` 额外保证 stderr 只有结构化诊断。库直调 `run()` 同样收敛，但不继承进程级 panic hook。

### 测试与工程

- `tests/pathspec.rs` 迁移到显式 `re:` / `glob:`；简写、`time:`、`lit:` 改为负向 `Usage(2)` 断言。
- `src/pathspec.rs` 新增 `validate_re_fragment`：拒绝 `re:` 片段里的顶层 `|` 与不配平括号（否则会逃逸捕获组、让段级剪枝静默失效）；补转义 / 冒号正则 / 嵌套量词单测。三类发现告警抽成 `warn_io` 并补结构化 JSON 与 `--quiet` 压制单测；`--max-depth` 与 `--path-spec` 组合时改为显式 warning。
- 新增 `tests/pathspec_scenario.rs`（8 项）与 `tests/fixtures/pathmatch/data`（12 个 NativeHeap 夹具）：夹具字节、非法 spec、目录尾不递归、4/12 精确命中、02-30 排除、段级剪枝、3 条 pss 抽取与 `--with-source`、captures 只读与 `--quiet` 对照。
- 新增 `tests/lib_run.rs`（6 项）：库直调 stdout 纯净、输出侧 BrokenPipe=0、`Runtime` 包裹读失败=1、**输入侧裸 IO BrokenPipe=0 的如实负向用例**、usage 结构化、panic 收敛为 runtime；用全局 Mutex 串行化 panic hook 安装。
- 旧 Python 校验原型下线，夹具与断言以 Rust 测试为单一真相；`scenarios/pathmatch/generate.py` 改为写入 `tests/fixtures/pathmatch/data`。
- 设计文档按当前实现重写到 `docs/cli-design.md` 与 `docs/path-spec-design.md`；`.trae/` 目录删除，README 与 CI 门禁的引用同步指向 `docs/`。
- CI：需要解析依赖的 cargo 步骤一律 `--locked`（`cargo fmt` 不适用）；Rust 1.88 MSRV job 含 `cargo test --all-targets --locked`；工具链固定为 1.88，避免 `-D warnings` 受新 lint 影响；三个独立门禁脚本 `.github/scripts/check_contract_docs.py`（必需文件断言、分组扫描过期文案、校验 12 个夹具）、`.github/scripts/check_test_count.py`（`-- --list` 汇总行统计）、`.github/scripts/check_fuzz_manifest.py`（`cargo metadata --locked`，去掉 `--no-deps`）；全部 `python -c` 内联移除，bash 与 pwsh 行为一致；删除与 `--all-targets` 重复的 agent 测试步骤。
- `tests/cli.rs` 新增 `--help` 的 PATH SPEC / ROADMAP 文案正向回归断言。
- 修复 GitHub CI：Rust 1.88 clippy 的 `uninlined_format_args` 会让 `tests/pathspec.rs` / `tests/pathspec_scenario.rs` 的 `assert_eq!` 在 `-D warnings` 下失败；两处改用内联格式参数。README 补上 `cargo +1.88.0 ...` 的本地同工具链复现命令。
- 新增 tag 驱动的发布流水线 `.github/workflows/release.yml`：`v*` tag 触发四个平台（Linux x86_64、Windows x86_64、macOS x86_64 / arm64）的 `--locked` release 构建与打包，由 `check_release_version.py` 统一校验版本、`package_release.py` 生成压缩包与 `SHA256SUMS`，发布 job 校验全部产物后写入 GitHub Release；CI verify 增加版本一致性步骤。
- 0.3.1 发布时 Rust 测试共 **158 项**（86 单测 + 21 Agent 契约 + 27 CLI + 3 兼容 + 6 库直调 + 7 pathspec + 8 场景），在 Rust 1.88 下全部通过。

### 0.4.0 时间表（已定稿）

| 项 | 决定 |
|---|---|
| `--path-regex` / `--root` | **已实现（本轮）**：与 `--path-spec` 并存，附选型决策表 |
| captures 求值注入 | **已实现（本轮）**：新增 `captures()` 阶段显式 opt-in，默认仍只读 |
| `slurp()` / `-O json` | **保留，不废弃** |
| 提取提示（hint） | **不做** |
| 库接口 | **不承诺稳定库 API、不发布库文档** |
| BrokenPipe 按输入/输出侧区分 | **已实现（本轮）**：输入侧读错输出 `runtime(1)` 诊断，不再静默返回 0；输出侧 `BrokenPipe` 退出 0 且不写诊断 |

> 最后一项由甲方技术第二轮复核要求增列：0.3.1 只做如实文档化与负向测试，未改 I/O 代码，因此把「输入侧读错被静默当成功」留到 0.4.0 闭环，避免把当前行为固化为长期契约。

## 0.3.0

面向开发者与 AI Agent 的接口面打磨。抽取语义、默认输出格式与既有退出码保持不变。

### 新增

- `--error-format text|json`：stderr 每行一条诊断；JSON 模式输出稳定字段 `code` / `message` / `exit_code`，`eval` 额外带 `stage` / `path` / `line` / `record`，warning 也结构化。
- `--quiet`（别名 `--silent`）：压制非致命 warning，错误始终输出。
- `--list`（别名 `--dry-run`）：只做文件发现并在 stdout 输出 JSONL 清单（`type` / `path`），不打开文件、不需要 `-e`，供 Agent 先确认输入集。
- `--no-stdin`：显式拒绝隐式 stdin 与 `-`，CI/Agent 不会因漏传路径而阻塞。
- `--completions bash|zsh|fish|powershell|elvish`：生成 shell 补全脚本（新增 `clap_complete`）。
- 完整 `--help` / `-h`：阶段速查、输入输出说明、Agent 契约、示例、退出码与内存代价提示。
- `tests/agent.rs`：21 项面向自动化调用者的契约测试（stdout 纯净、结构化 stderr、退出码、清单、补全、限制行为、稳定性）。
- 分发元数据：`rust-version`、keywords / categories、`LICENSE`；CI 增加 Agent 契约测试与分发元数据检查。

### 修复

- XPath 未绑定前缀不再触发 `sxd-xpath` panic（rc=101）：编译期返回 `Query(2)` 并提示 `--ns PREFIX=URI`。
- 增加 `catch_unwind` 兜底：主线程 unwind panic 转为 `runtime` 诊断（退出 1），JSON 模式下 stderr 保持纯净（0.3.1 已把该承诺收窄为「无条件收敛 + JSON 模式额外保证 stderr 纯净」，不再作全局 rc=101 断言）。
- `--max-results` 触顶立即终止：不再继续遍历文件、不再重复报错，`-O json` 不输出残缺聚合数组。
- 失败运行（`-O json`）清空待写聚合，避免输出看似完整统计的部分数组；jsonl / text 已产出的记录保留。
- 非 UTF-8 转码路径纳入 `--max-input-size`：原始字节读取带上限，避免转码前无界 `read_to_end` 的 OOM 风险；解码后不再二次套用同一上限（GB18030 会膨胀，曾误拒合法文件）。
- 修正 `--ns` 文档：URI 实际参与文档命名空间匹配，等价 URI 的不同前缀可命中。
- 无路径且 stdin 为终端时返回 `Usage(2)` 并提示显式输入，避免 Agent 挂起；显式 `-` 仍可交互读取。
- `sample/CASES.md` 的「已知待修项」更新为已修复说明，与 0.3.0 行为一致。
- `--help` 固定 `Usage: ux ...`（`bin_name`），Windows 不再显示 `ux.exe`；`--list` 在交互终端且无路径时不再被 stdin 保护误拒（补回归单测）。

### 内部变更

- 新增 `src/diagnostic.rs` 统一收口 stderr；`AppError` 增加 `Limit` 变体、`ErrorCode` 与 `diagnostic()`；`discover` / `InputSource::open` 改由 `Reporter` 输出。
- `Cargo.toml` 版本升至 0.3.0；`-e` 改为 `Option<String>`，仅 `--list` / `--completions` 时可省略。

## 0.2.0

按 v3 设计完成阶段 0–6：类型静态化、文件发现、slurp/split 会话聚合、输入卫生、输出收口与端到端测试。

### 新增

- DSL：`slurp()`（跨文件全局聚合）、`split(PATTERN)`；编译期 `TypeSet` 类型上界检查。
- `attr()` 可直接读取 `xpath("//@href")` 产生的属性节点。
- 文件发现：目录递归剪枝、glob、`--fuzzy`（nucleo-matcher）、`--max-depth`、`--exclude`、`--no-default-ignore`、稳定排序与去重。
- 输入卫生：`--encoding`、`--force-text`、BOM 剥离、UTF-16 豁免的二进制探测、`--max-input-size`、`--max-record-size`、CRLF 剥离、`--skip-incompatible`。
- 输出：`-O json` 默认缩进 + `--compact`、`--max-results`、`--line-buffered`（终端自动启用）、64 KiB 批量刷新。
- jq 数值契约：显式 `Val → JsonValue` 转换，大整数字面量保真，`NaN`/`±Inf` 映射为 `null`。
- 端到端测试：`tests/cli.rs`（26 项，含 HTML 隐式 `<tbody>` / `<template>` / `<noscript>` / 大小写折叠专项）、`tests/jq_compat.rs`（3 项）、CI 双平台门禁、`fuzz/` DSL 解析骨架。
- 样本夹具：`sample/` 下 41 个文件覆盖全部输入格式与边界；`sample/generate.py` 可重建非 UTF-8/二进制夹具，`sample/smoke.py` 提供 45 条可执行断言并已接入 CI。

### 破坏性变更与迁移

| 旧行为 | 新行为 | 迁移 |
|---|---|---|
| `--with-source -O text` 静默输出 JSON 行 | `Usage(2)`，提示互斥 | 改用 `-O jsonl` 或 `-O json` |
| `--fuzzy` 静默忽略、全量输入 | 正常过滤 | 无需改动；如需旧行为，去掉该参数 |
| `-` 多次：`Query(2)` | `Usage(2)` | 无 |
| `jq(nan)` / `jq(infinite)` 运行期错误 | 输出 `null` | 无 |
| 每结果 flush（慢但管道即时可见） | 默认批量 flush | 管道需 EOF 前可见时加 `--line-buffered` |
| `-O json` 紧凑单行 | 默认缩进 2 空格 | 需紧凑时加 `--compact` |
| 空 glob → 打开失败、退出 1 | 无输出 + warning、退出 0 | 依赖退出码 1 的脚本需调整 |
| 显式二进制文件按文本读 | 报错退出 1 | 确需按文本处理时加 `--force-text` |
| 目录内二进制按文本读 | warning 跳过、退出 0 | 同上 |

### 修复

- v0.1 的 `jq` 结果经 `to_string → from_str` 回环：`NaN`/`Infinity` 打印为非法 JSON 导致解析失败；改为枚举遍历转换。
- v0.1 的 `--fuzzy` 死开关静默全量输入。
- 深层嵌套的 DSL 括号会递归触发 pest 的 `group` 规则，约 500 层时进程栈溢出终止；现在由 `check_nesting(128)` 前置拦截并返回明确的 `Query(2)`。

### 内部变更

- DSL 结构解析从「手写字节状态机 + winnow」换成 **pest 2 PEG**（新增 `src/dsl.pest`）：顶层管道切分、字符串/括号配平、任意井号原始字符串统一由语法描述；`src/dsl.rs` 只保留阶段名分派、转义解码与深度守卫。移除直接依赖 `winnow`（`Cargo.lock` 中仍作为 `toml`/`clap` 的传递依赖）。
- 未启用 pest 的 `stack-guard` feature（嵌套已限深，动态栈扩展无收益）；也未使用 `pest::set_call_limit`，因为它按输入长度计数，会误拒长正则。注：`pest 2.9.6` 的默认 `std` feature 本身会带入 `pest_stack_guard`/`stacker`/`psm`/`cc` 构建期依赖，关掉 `stack-guard` 不会移除它们。
- 新增 10 项 DSL 单测：任意井号 raw string、井号数不匹配、字符串内含 `)`/`|`、多字节字符、空白容忍、深度边界、2 万字符长参数、2000 条确定性乱码输入不 panic。

## 0.1.0

初始实现：jq / XPath / 正则组合流水线，JSON、JSONL、YAML、TOML、XML、HTML、text、CSV/TSV 输入，jsonl/text/json 输出。
