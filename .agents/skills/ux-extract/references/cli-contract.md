# ux CLI 契约参考

## 命令形态

```
ux [FLAGS] -e 'stage(...) | stage(...)' [PATH|GLOB|- ...]
```

`-e` / `--extract` 是必填项，唯一例外是 `--list` 与 `--completions`。管道表达式必须是**一个参数**；`|` 在括号深度为 0 且不在字符串内时才切分阶段，因此 `jq(.a | .b)` 不会误拆。阶段参数支持 `r"..."` / `r#"..."#` 原始字符串与 `\n \r \t \\ \' \"` 六种转义。DSL 括号嵌套上限 128 层，超限报 `query`（退出 2）。不想和 shell 的引号规则打交道时，把全部参数写进文件用 `--args-file PATH` 传入，见下表。

## 关键参数

| 参数 | 作用 |
|---|---|
| `-e`, `--extract` | 管道表达式 |
| `--input-format FORMAT` | `auto\|json\|jsonl\|yaml\|toml\|xml\|html\|text\|csv\|tsv`。没有短名：旧的 `-f` / `--format` 已删除，用了会退出 2 并提示新名 |
| `--output-format MODE` | `jsonl`（默认）\| `text` \| `json` \| `csv` \| `tsv`。没有短名：旧的 `-O` / `--output` 已删除，处理方式同上 |
| `--csv-columns a,b,c` | 只配合 `--output-format csv\|tsv`：固定列的顺序和范围。不在列表里的键丢弃，缺的键留空；不给时表头取首条记录的键（字典序），多出的键报错 |
| `--key-order a,b,c` | 只配合 `--output-format jsonl\|json`：列出的键按给定顺序排在每条结果的最前，其余键仍按字典序跟随；嵌套对象不受影响。不指定时全部按字典序。不能与 `--with-source` 同用（那时结果被包成 `{value, source}`） |
| `--text-mode` | `lines`（默认）\| `raw` |
| `--encoding` | `utf-8\|utf-16le\|utf-16be\|gbk\|gb18030\|auto` |
| `--ns PREFIX=URI` | XPath 前缀绑定，可重复；URI 与文档命名空间 URI 匹配 |
| `--path-spec SPEC` | 结构化路径匹配，与位置参数互斥；默认以当前目录为锚，`--root` 可改 |
| `--path-regex REGEX` | 对归一化相对路径做后置正则过滤（可重复，全 AND），不剪枝 |
| `--root DIR` | 发现基准目录：相对位置参数与 `--path-spec` 都以它为锚（默认当前目录）；绝对位置参数不受影响 |
| `--sort-by CAPTURE[:num]` | 按 path-spec 命名捕获排序；`CAPTURE` 字符串、`CAPTURE:num` 数值；捕获名必须是 spec 会产出的，否则 `Usage(2)` |
| `--list`, `--dry-run` | 只输出输入集 JSONL，不读文件内容；每行带 `type`/`path`（及 path-spec 的 `captures`），并追加 `format`（仅当格式可由 `--input-format` 或扩展名确定；内容无关提示） |
| `--completions SHELL` | bash / zsh / fish / powershell / elvish |
| `--args-file PATH` | 从文件读参数，shell 只经手一个路径：一行一个参数、原样读取，空行与 `#` 开头的行忽略；UTF-8（可带 BOM）或带 BOM 的 UTF-16。在原位展开，可与命令行参数混用（同一选项重复会报 `cannot be used multiple times`，不会覆盖）；不能嵌套，裸 `--` 之后不展开；读不到或编码不对是 `Usage(2)`。含 `"`、`\`、`//` 的参数优先用它 |
| `--error-format` | `text`（默认）\| `json` |
| `--quiet`, `--silent` | 只压**非结果影响** warning，错误照常输出；结果影响 warning（跳文件/空文件/没命中/零匹配）照出，JSON 带 `"category":"result_set"` |
| `--require-match` | 没有任何结果时退出 1（`code: no_match`），不区分原因；`--list` 清单为空同样退出 1。输入来自管道、或空结果必须算失败时使用 |
| `--no-stdin` | 完全拒绝 stdin（隐式或 `-`），CI / agent 必加 |
| `--with-source` | JSON 输出下是 `{value, source:{path,line,record,captures}}`；csv/tsv 下改为在每行最前面加 `source_path`、`source_line`、`source_record` 三列（`--path-spec` 下再加 `source_captures`）。与 `--output-format text` 互斥。`source.path` 与 `--list` 的 `path` 一致使用 `/` 分隔符，可直接对账 |
| `--fuzzy QUERY` | 对归一化相对路径做后置模糊过滤（不做目录剪枝） |
| `--exclude GLOB` | 追加排除 glob，可重复 |
| `--no-default-ignore` | 关闭默认忽略表（`.git`、`.hg`、`.svn`、`target`、`node_modules`、`.venv`、`__pycache__`、`.trae`） |
| `--max-depth N` | 目录递归深度；`--path-spec` 下被忽略并告警 |
| `--skip-incompatible` | 跳过首阶段无法处理的源文件 |
| `--strict` | 首个文件错误即停 |
| `--force-text` | 绕过二进制检测 |
| `--max-input-size` | 整文档上限，默认 256MiB，`0` 不限 |
| `--max-record-size` | 单行/记录/切分片段上限，默认 8MiB |
| `--max-results N` | 第 N+1 条**结果**时报错退出 1，立即停止。注意：它限制的是输出端记录数，不是流入 `slurp()` 的输入数——`slurp()` 会先吃进全部输入再产出 1 条聚合结果，因此 `--max-results` 无法截断 slurp 的输入，只作用于聚合后（或 slurp 后各阶段展开）的输出记录 |
| `--line-buffered` | 逐条 flush；长驻管道必加 |
| `--compact` | 关闭 `--output-format json` 缩进 |

## 9 个阶段

| 阶段 | 接受 | 输出 |
|---|---|---|
| `jq(FILTER)` | Data / Text | JSON 字符串回落 Text，其余 Data |
| `xpath(EXPR)` | Node | nodeset 展开为 Node；标量结果为 Text/Data |
| `re(PATTERN)` | Text | 无捕获组输出完整匹配 Text；有捕获组输出含 `0`/`1`/命名键的 Data 对象 |
| `tostring()` | 任意 | string-value / 原样 / 紧凑 JSON → Text。旧名 `text()` 仍可用，但文档、`--help` 和诊断里只写 `tostring` |
| `attr(NAME)` | 元素或属性 Node | 属性值 Text，缺失则 0 条 |
| `split(PATTERN)` | Text | 按正则切分的 Text 片段，空片段丢弃、不 trim |
| `slurp()` | 任意 | 全部输入收敛为一个 Data 数组，至多一个，跨文件全局 |
| `captures()` | 任意 | `--path-spec` captures 对象（显式 opt-in；无 path-spec 时为 null）→ Data |
| `check(FILTER)` | Data / Text | 断言每条记录满足 FILTER（jq 真值）；通过则原样传递，失败为 `eval(1)` |

编译期做类型上界检查（`slurp() | xpath(...)` 这类组合在读取输入前报错退出 2）；运行期仍有值级类型检查。

## 输入与输出

- `--input-format auto` 依赖扩展名；无扩展名的 JSONL 会被误判为 JSON，必须显式 `--input-format jsonl`。YAML/TOML/CSV/TSV 也建议显式指定。
- BOM 会被剥离；`auto` 回退 GB18030 时 stderr 有 `assumed GB18030` warning。转码前原始字节受 `--max-input-size` 约束，解码后不再二次套用。
- 输出换行恒为 LF。`--output-format jsonl` 每行紧凑 JSON；`--output-format json` 聚合成数组（默认缩进 2）；`--output-format text` 原样文本。
- `--output-format csv` / `tsv`：一个对象一行，逐行流式输出。只有对象能成行，其余类型报错并提示用 `jq({column: .})` 整形。单元格：字符串原样、数字保精度、`null` 与缺失留空、数组/对象为紧凑 JSON；按 RFC 4180 转义，LF 行尾，无 BOM（Excel 请走「从文本/CSV」导入）。
- csv/tsv 的表头：给了 `--csv-columns` 就按它来（此时零结果也输出表头）；没给则取首条记录的键，按字典序（此时零结果不输出任何内容）。
- csv/tsv 遇到多出表头以外的键、或不能成行的值，会输出 `code: eval`、`stage: csv|tsv` 的诊断并**立即停止整个运行**，不论 `--strict`。已写出的行保留，退出 1。宁可失败，不静默少一列。
- csv/tsv 加 `--with-source`：每行最前面自动加 `source_path`（正斜杠；stdin 留空）、`source_line`（`--text-mode raw` 下留空）、`source_record`，用了 `--path-spec` 再加 `source_captures`（紧凑 JSON）。这几列顺序固定，`--csv-columns` 只能列数据列，出现 `source_` 开头的名字是 `Usage(2)`；记录里有同名的键会按表格形状错误停止。
- `--output-format json` 与 `slurp()` 会在写第一个字节前缓存全部结果；`--with-source` 叠加 `slurp()` 只保留第一条来源，同用时有一条 warning 提醒。
- 文件按归一化相对路径字典序串行处理；`--list` 顺序与实际处理顺序一致，多次调用字节级稳定。

## 诊断与退出码

`--error-format json` 时 stderr 每行一个对象：

```json
{"code":"usage","message":"...","exit_code":2}
{"code":"eval","message":"...","exit_code":1,"stage":"jq","path":"a.json","line":7,"record":3}
```

`code` / `message` / `exit_code` 恒存在；`eval` 追加 `stage` / `path` / `line` / `record`，缺失的 `path` / `line` 显式为 `null` 而非缺键。与某个输入有关的 `warning`（空文件、编码回退、二进制跳过、格式不兼容、遍历失败）带 `path`（正斜杠；stdin 为 `null`），不必从 `message` 里解析路径。字段只追加不重命名。文本模式保持 `ux: ...` 单行。

| `code` | 含义 | 退出码 |
|---|---|---|
| `query` | 管道语法 / 阶段编译失败（含未绑定 XPath 前缀） | 2 |
| `usage` | 参数非法或互斥 | 2 |
| `eval` | 求值阶段失败；csv/tsv 的表格形状错误也在这里，`stage` 为 `csv` / `tsv`，并立即停止整个运行 | 1 |
| `runtime` | 运行期错误（含收敛后的 panic） | 1 |
| `limit_exceeded` | `--max-results` 触顶 | 1 |
| `no_match` | `--require-match` 下没有任何结果（含 `--list` 清单为空） | 1 |
| `io` | IO 错误 | 1 |
| `warning` | 非致命告警 | 0 |

退出码：`0` 成功（含零匹配）、`1` 运行期错误、`2` 参数/编译错误。`--max-results` 触顶时 `--output-format json` 不会吐残缺数组。

## 稳定保证与当前行为

跨版本稳定：stdout 只承载数据；stderr 每条诊断一行；`--quiet` 只压**非结果影响** warning；错误必出；0/1/2 退出码；字典序串行；`--no-stdin` 与 TTY 保护；`catch_unwind` 无条件把主线程 unwind panic 收敛为 `runtime(1)`，JSON 模式额外安装空 panic hook 保证 stderr 纯净。

0.4.0 行为：BrokenPipe 按 **I/O 方向**区分——**输出侧** `AppError::Io(BrokenPipe)` 退出 0 且不写诊断（正常终止）；**输入侧**的读操作报错为 `runtime(1)` 诊断。上游命令提前退出不是读错误：它只是关闭管道，`ux` 读到 EOF 后照常处理已读到的完整记录并退出 0，只有记录在中途被截断才报错。因此 `rc=0` 且 stdout 空且 stderr 空表示「stdin 读到 EOF 且没有记录匹配」，也可能是上游什么都没写就退出了；需要确定性时改用文件输入或 shell 的 `pipefail`。

## `rc=0` 且 stdout 为空的决策表

| stderr | 含义 | 动作 |
|---|---|---|
| 空 | stdin 读到 EOF 且没有记录匹配；也可能是上游命令什么都没写就退出了 | 复核表达式与 `--input-format`；输入来自管道且要确定性时，改用文件或 `pipefail`，或加 `--require-match` 让空结果直接失败 |
| `no input files matched` | glob / 目录 / `--path-spec` 没命中 | `ux --list` 复核输入集 |
| `no input files left after --fuzzy/--path-regex filtering` | 发现的文件被后置过滤全部滤掉 | 去掉过滤条件跑 `ux --list`，再检查 `--fuzzy` / `--path-regex` |
| `binary input skipped` / `incompatible` | 文件被跳过 | 加 `--force-text` 或调整首阶段 |
| `empty file (no records)` | 0 字节文件已打开但不产生记录（空 stdin 不警告） | 对账时记为「空」而非「缺失」 |
| `assumed GB18030` | 编码回退 | 显式 `--encoding` |
| `processed N file(s), 0 results` | 打开 ≥1 个文件但产物 0 条（无错误） | 这是零匹配的可见信号；复核表达式 / `--input-format` |

这三条警告的末尾都会写明补救办法：加上 `--require-match`，空结果就以退出 1 结束。已经加了时，警告不再重复提示。

结果影响型 warning（`no input files matched` / `binary input skipped` / `incompatible` / `empty file` / `processed N file(s), 0 results`）**不受 `--quiet` 压制**，JSON 带 `"category":"result_set"`——依赖退出码时也可放心加 `--quiet`。

## 常见陷阱

- `--help` / `--version` / `--completions` 的 stdout 是给人或 shell 看的，不是数据。
- 非 strict 模式下单文件出错仍会继续处理其余文件，`rc=1` 且已产出的 jsonl/text 结果保留；`--output-format json` 失败时不输出部分聚合。两类错误例外，有无 `--strict` 都立即停止：`--max-results` 触顶、csv/tsv 的表格形状错误。
- `--output-format csv` / `tsv` 只接受对象。需要固定的列顺序、或记录的键不统一时，用 `--csv-columns` 明确列出要的列。
- 旧参数名 `-f`、`-O` 已删除；旧阶段名 `text()` 仍可用。写新命令一律用 `--input-format`、`--output-format`、`tostring()`。
- HTML 容错树会插入隐式 `<tbody>` 并折叠标签/属性名为小写，`//table/tr`、`//A` 可能静默零匹配。
- CSV 字段一律字符串，数值比较前用 `jq(.n |= tonumber)`。
- `regex` crate 无回溯引用、无 lookaround。
- `jq()` 阶段由 jaq 求值，不是完整的 jq：没有 `input` / `inputs`、`@csv` / `@tsv`、`$ENV`（`env` 可用）；`from_entries` 只认 `key` / `value`；`debug` / `stderr` 不产生任何输出；对象键按字典序输出，需要别的顺序时用 `--key-order`；字符串结果是文本值，`--output-format text` 下不带引号。完整清单见 README 的「`jq()` 阶段与 jq 的差异」。
- Shell 会改写参数：bash / zsh / pwsh 7+ 用单引号包住 `-e`；Windows PowerShell 5.1 不转义 `"`，要写成 `\"`，否则报 `invalid pipeline at byte 0`；cmd.exe 把 `\"` 当引号结束，后面的 `<`、`|` 成了重定向，含 `"` 的 `-e` 基本写不对；Windows Git Bash / MSYS2 会把 `-e` 里的 `//a`、`//b:book` 改写成 UNC 路径（设 `MSYS2_ARG_CONV_EXCL='*'`）。拿不准就用 `--args-file`，参数不经过任何 shell。
- `--skip-incompatible` 只判断首阶段与源文件类型，阶段链中段的类型不匹配仍是错误。
- 默认 64 KiB 输出缓冲；长驻管道（如 `tail -f`）务必加 `--line-buffered`。

## 能力边界

不做网络访问、并发、稳定库 API、完整 jq / XPath 1.0 兼容、join、跨文件关联、结果重排序（`--sort-by` 仅按 captures 显式排序）、提取提示（hint）。schema 断言用 `check(FILTER)` 逐条校验（局部、非关系）。captures 只读元数据，需 `captures()` 阶段显式注入。库直调 `run()` 仅用于内部分层与测试，不承诺 API 稳定性。
