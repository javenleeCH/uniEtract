# ux — UniExtract

把 jq、XPath、正则放进同一条记录流的 Rust CLI。不依赖外部 `jq` 或 shell，运行时无需外部 C 库（pest 的传递依赖只在构建期编译少量平台栈辅助代码）。

> **定位一句话**：`ux` 是 **map 优先、单二进制、流式逐条**的抽取工具——每条记录独立处理（map），跨记录聚合（reduce）只有 `slurp()` 一个入口且放弃流式。`jq` 阶段用的是 `jaq`（jq 的**子集**，只保证实测过的函数），`group_by` 需先 `slurp()`；大数据的分组/关联统计请落盘后交给真正的引擎（jq/Spark/DuckDB 等）。

## 安装

```powershell
cargo build --release            # 产物：target/release/ux
cargo install --path .           # 安装到 ~/.cargo/bin/ux
ux --version                     # ux 0.6.0
ux --completions powershell      # 生成补全脚本到 stdout
```

需要 Rust 1.88+（edition 2024，MSRV 由 CI 的 1.88 job 与 `cargo build --locked` 双重把关）。MIT 许可见 `LICENSE`。Shell 补全支持 bash / zsh / fish / powershell / elvish。

不想编译时，可以直接用 GitHub Releases 上的预编译包：四个平台的下载地址、校验和安装步骤都在文末「Agent Skill」的安装块里，把它整块复制给 Agent 即可。

当前版本 `0.6.0`：`Cargo.toml`、`Cargo.lock`、`ux --version` 与 `CHANGELOG.md` 保持一致，由 `v0.6.0` tag 经 GitHub Actions 自动发版。变更记录见 `CHANGELOG.md`。

## 30 秒上手

```powershell
'{"id":1}', '{"id":2}' | ux --input-format jsonl --output-format text -e 'jq(.id)'   # 1 / 2，逐行输出
ux --list .\sample\basic\                                    # 先看清将处理哪些文件
ux --help                                                    # 阶段速查 + Agent 契约 + 示例
```

## 从 0.4.x 迁移

相对 0.4.1 有三处改名，详见 `CHANGELOG.md` 的「不兼容改动」：

| 旧 | 新 | 旧写法现在怎样 |
|---|---|---|
| `-f`、`--format` | `--input-format` | 不再接受：退出 2，报错里直接写出应改用的参数 |
| `-O`、`--output` | `--output-format` | 同上 |
| 阶段 `text()` | 阶段 `tostring()` | 仍然可用，但不再出现在文档、`--help` 和补全里；诊断中的 `stage` 写 `tostring` |

作为取值的 `text` 不变：`--input-format text` 按纯文本读，`--output-format text` 原样输出。

## 快速开始

在仓库根目录运行。文件都在 `sample/` 下，每条命令都能直接复制，注释里是实际输出。

```powershell
# JSON 取字段 → 正则命名捕获 → 重整形（输出 42 / 7 / 99）
ux --output-format text -e 'jq(.users[].msg) | re(r"user=(?<id>\d+)") | jq(.id)' sample/basic/users.json

# HTML 链接 → 属性 → 正则 → 取值（输出 example.com / example.org）
ux --output-format text -e 'xpath("//a") | attr("href") | re(r"^https://(?<host>[^/]+)") | jq(.host)' sample/basic/page.html

# 日志逐行流式抽取（输出 disk full / connection reset）
ux --input-format text --output-format text -e 're(r"ERROR: (?<message>.*)") | jq(.message)' sample/basic/app.log

# JSONL 过滤（输出 2）
ux --input-format jsonl --output-format text -e 'jq(select(.level == "ERROR")) | jq(.n)' sample/basic/events.jsonl

# 全局聚合：先 slurp() 成一个数组，再用 jq 做 reduce（输出 3）
ux --input-format jsonl --output-format text -e 'slurp() | jq(length)' sample/basic/events.jsonl

# 分组统计（输出 [{"count":1,"level":"ERROR"},{"count":2,"level":"INFO"}]）
ux --input-format jsonl -e 'slurp() | jq(group_by(.level) | map({level: .[0].level, count: length}))' sample/basic/events.jsonl

# raw 文本先按分隔线切分（输出 123456 / 654321）
ux --input-format text --text-mode raw --output-format text -e 'split(r"\r?\n-{3,}\r?\n") | re(r"id=(?<id>\d+)") | jq(.id)' sample/edge/split.txt

# 目录递归 + 模糊过滤 + 跳过不兼容文件（输出 db.prod）
ux --fuzzy prodconfig --skip-incompatible --output-format text -e 'jq(.database.host)' sample/discover

# CSV 字段一律是字符串；check() 逐条断言，不满足就报错（输出 1 / 2 / 3）
ux --input-format csv --output-format text -e 'jq(.id |= tonumber) | check(.id > 0) | jq(.id)' sample/basic/jobs.csv

# 转成 CSV 抽表：一个对象一行，列顺序由 --csv-columns 指定（输出 id,name / 1,alice / 2,bob / 3,carol）
ux --output-format csv --csv-columns id,name -e 'jq(.users[])' sample/basic/users.json

# Agent：先确认输入集，再抽取并拿结构化诊断（输出 {"level":"ERROR","n":2}）
ux --list sample/basic
ux --error-format json --input-format jsonl -e 'jq(select(.level == "ERROR"))' sample/basic/events.jsonl
```

`slurp()` 是唯一的跨记录 reduce，内存与记录数成正比；更多的聚合写法见 `.agents/skills/ux-extract/references/recipes.md`。

## 流水线阶段

| 阶段 | 接受 | 输出 |
|---|---|---|
| `jq(FILTER)` | Data / Text | JSON 字符串回落 Text，其余 Data |
| `xpath(EXPR)` | Node | nodeset 展开为 Node；字符串/数字/布尔为 Text/Data |
| `re(PATTERN)` | Text | 无捕获组：完整匹配 Text；有捕获组：含 `"0"`/`"1"`/命名键的 Data 对象 |
| `tostring()` | 任意 | string-value / 原样 / 紧凑 JSON → Text |
| `attr(NAME)` | 元素或属性 Node | 属性值 Text（缺失则 0 条） |
| `split(PATTERN)` | Text | 按正则切分的 Text 片段，空片段丢弃、不 trim |
| `slurp()` | 任意 | 所有输入收敛为一个 Data 数组；至多一个，跨文件全局 |
| `captures()` | 任意 | `--path-spec` captures 对象（显式 opt-in；无 path-spec 时为 null）→ Data |
| `check(FILTER)` | Data / Text | 断言每条记录满足 FILTER（jq 真值）；通过则原样传递，失败为 `eval(1)` |

`captures()` 是**替换**而非**合流**：它丢弃上游记录内容，只输出 captures 对象（你不用 `--path-spec` 时为 `null`，仍在流中占位）。想把「抽取结果 + captures 字段」拼成一条扁平记录，当前需 `--with-source` 输出 `{value, source:{captures,...}}` 后由外部 jq 关联（跨文件/跨记录 join 属能力边界，见「已知限制」）。

`re(PATTERN)` 有捕获组时，每条匹配产出的对象同时含 `"0"`（完整匹配）、`"1"`/`"2"`…（编号捕获组，编号按 pattern 里左括号出现的顺序）与命名键（如 `"pss"`）。某次匹配里没参与匹配的编号组为 `null`（例如可选组）；按命名键取值更稳。

参数字符串支持 `r"..."` / `r#"..."#` 原始字符串（任意井号数）与 `\n \r \t \\ \' \"` 六种转义。管道符只在括号深度为 0 且不在字符串内时切分，所以 jq 自身的 `.a | .b` 不会被误拆。没有「字面 `|`」转义。阶段参数里可以换行，适合写带注释的 `(?x)` 正则正则注释用 `(?x)` 模式下的 `#`；Perl 风格的 `(?#...)` 不受支持。

DSL 结构由 `pest` 的 PEG 语法（`src/dsl.pest`）描述，`src/dsl.rs` 负责阶段名与字面量解码；阶段名以 Rust 的 `StageSpec` 为唯一事实来源。

编译期会做**类型上界检查**：`slurp() | xpath(...)` 这类确定不可能的组合会在读取输入前报错（退出 2）。运行期仍保留值级类型检查，因为 `jq` 的输出类型取决于值。

### `jq()` 阶段与 jq 的差异

`jq()` 阶段由 jaq 求值（当前锁定 jaq-core 3.1.2、jaq-std 3.0.4、jaq-json 2.0.3）。常用的路径、字符串、正则、数学、时间、聚合、赋值、`reduce` / `foreach`、`label` / `break` 和解构语法都可用。下面是实测到的差异；`tests/jq_compat.rs` 把它们固定成测试，依赖升级后若有变化会在 CI 里暴露。

| 方面 | jq | `ux` 的 `jq()` 阶段 |
|---|---|---|
| `-e`、`-f`、`-s` | `--exit-status`、`--from-file`、`--slurp` | `-e` 是管道表达式；输入格式是 `--input-format`，没有 `-f` 短名；没有 `-s`，改用 `slurp()` 阶段 |
| 顶层 `\|` | jq 自己的管道 | 分隔 `ux` 的阶段；jq 自己的管道写在括号里，如 `jq(.a \| .b)` |
| 字符串结果 | JSON 字符串 | 文本值：`--output-format jsonl` 输出 `"x"`，`--output-format text` 输出不带引号的 `x` |
| 对象键序 | 保留输入顺序 | 一律按字典序输出。需要别的顺序时加 `--key-order z,a`，列出的键按给定顺序排在最前，其余键仍按字典序跟在后面 |
| `infinite`、`nan` | 一个极大的数 / `null` | 一律输出 `null` |
| `from_entries` | 接受 `key`、`k`、`name` 等简写 | 只认 `key` / `value`；`k` / `v` 写法会把键丢成 `null` |
| `debug`、`stderr` | 写到 stderr | 不产生任何输出，值原样通过 |
| 跨记录 | `input`、`inputs` 读取后续输入 | 没有；跨记录先 `slurp()` |
| 退出码 | 最后一条输出为 `null` 或 `false` 时是 1 | 只有 0 / 1 / 2，零匹配是 0 |

**不支持**（编译期 `query`，退出 2）：

- 格式化：`@csv`、`@tsv`、`@base32`、`@base32d`、`ascii`
- 输入流：`input`、`inputs`、`input_filename`、`input_line_number`
- 环境与位置：`$ENV`（`env` 可用）、`$__loc__`、`builtins`
- 路径：`leaf_paths`、`tostream`、`truncate_stream`
- 其他：`toarray`、`isvalid`、`getpath/2`、`ldexp`、`have_decnum`、`have_literal_numbers`、`date`、`dateadd`

## 输入与输出

- 格式：JSON、JSONL/NDJSON、YAML（多文档）、TOML、XML、HTML、text/log、CSV/TSV。`--input-format auto` 先按扩展名，未知扩展名只保守嗅探 JSON 与 HTML/XML，其余按文本；YAML/TOML/CSV/JSONL 请显式指定 `--input-format`。
- 编码：`--encoding utf-8|utf-16le|utf-16be|gbk|gb18030|auto`。BOM 会被剥离；`auto` 回退 GB18030 时会在 stderr 说明。UTF-16 不会被误判为二进制。转码前的原始字节也受 `--max-input-size` 约束，解码后不再二次套用同一上限。
- 路径：文件、目录（递归）、glob、`-`（stdin）。目录默认忽略 `.git`/`target`/`node_modules` 等；`--exclude GLOB`、`--no-default-ignore`、`--max-depth` 控制范围；`--fuzzy QUERY` 是后置过滤，不做目录剪枝。`--list`（别名 `--dry-run`）只输出待处理清单而不读文件；`--no-stdin` 显式拒绝 stdin。输出顺序按相对路径字典序，处理永远串行。`--list` 清单每行带 `type` / `path`（及 `--path-spec` 的 `captures`），并追加 `format`（仅当格式可从 `--input-format` 或扩展名确定；内容无关提示，未知扩展名省略该字段）。
- 输出：`--output-format jsonl`（默认，每行紧凑 JSON）、`--output-format text`（原样文本）、`--output-format json`（聚合成数组，默认缩进 2 空格，`--compact` 关闭）、`--output-format csv` / `tsv`（一个对象一行，见下面的「CSV / TSV 输出」）。换行恒为 LF。对象键默认一律按字典序输出，不是输入顺序；需要别的顺序时加 `--key-order id,name`，它只在你指定时生效，列出的键按给定顺序排在最前，其余键仍按字典序跟在后面，嵌套对象不受影响。
- `--with-source` 在 JSON 输出下把每条结果包成 `{value, source:{path,line,record}}`；在 CSV/TSV 下变成每行最前面的几列来源列（见下面的「CSV / TSV 输出」）。它与 `--output-format text` 互斥。`source.path` 与 `--list` 的 `path` 一致使用 `/` 分隔符（Windows 上也如此），两份输出可直接对账。
- 体积：`--max-input-size`（整文档格式）、`--max-record-size`（单行/单记录/切分片段）。`0` 表示不限。上限按字节计，恰好等于上限时通过。CSV/TSV 的记录大小只计各字段内容的字节：字段间的分隔符、包裹字段的引号、记录结尾的换行不计；引号内部（属于字段内容）的换行照常计入。
- 结果：`--max-results N` 在第 N+1 条时报错退出 1，立即终止且不输出残缺聚合，不静默截断。
- 诊断：`--error-format text|json`（默认 text）控制 stderr 编码；`--quiet`（别名 `--silent`）压制**非结果影响**的 warning，错误始终输出。改变结果集的 warning（`no input files matched` / `binary input skipped` / `incompatible` / `empty file` / `processed ... 0 results` 等）**不受 `--quiet` 压制**，JSON 模式带 `"category":"result_set"`。

### CSV / TSV 输出

`--output-format csv`（逗号分隔）和 `--output-format tsv`（制表符分隔）把结果写成一张表，可以直接交给 pandas 或 Excel 的导入：

```powershell
# 一个对象一行；列顺序由 --csv-columns 指定（输出 id,name / 1,alice / 2,bob / 3,carol）
ux --output-format csv --csv-columns id,name -e 'jq(.users[])' sample/basic/users.json
```

| 规则 | 说明 |
|---|---|
| 什么能成行 | 只有对象，一个对象一行。数组、字符串、数字、布尔、`null` 一律报错，提示用 `jq({column: .})` 整形 |
| 表头 | 给了 `--csv-columns a,b,c` 就按它来，列表的顺序就是列的顺序；没给则取第一条记录的键，按字典序 |
| 列的范围 | 给了 `--csv-columns`：不在列表里的键按设计丢弃，缺的键留空。没给：后面的记录缺键留空，**多出表头以外的键则报错**，诊断写明是哪个键、哪条记录 |
| 单元格 | 字符串原样；数字保留精度；`true` / `false` 原样；`null` 和缺失留空；数组、对象写成紧凑 JSON 文本 |
| 转义 | RFC 4180：字段含分隔符、引号、CR 或 LF 时加引号，内部的引号写两遍；行尾恒为 LF；UTF-8，无 BOM |
| Excel | 无 BOM 的 UTF-8 在 Excel 里双击打开会把中文读成乱码，请用「数据 → 从文本/CSV」导入；pandas 不受影响 |
| 流式 | 逐行写出，和 `jsonl` 一样，不像 `--output-format json` 那样先缓存全部结果 |
| 空结果 | 没给 `--csv-columns` 时什么都不输出，因为表头无从得知；给了则只输出表头，下游读到一张空表 |
| 来源 | 加 `--with-source` 后，每行最前面多出 `source_path`、`source_line`、`source_record` 三列，顺序固定；用了 `--path-spec` 再加一列 `source_captures`（紧凑 JSON）。路径用正斜杠，stdin 的路径留空，`--text-mode raw` 下行号留空 |

多出表头以外的键时，`ux` 不会静默少一列。它输出一条 `eval` 诊断（`stage` 为 `csv` 或 `tsv`，带出错记录的 `path` / `line` / `record`），然后**立即停止整个运行**，不管有没有 `--strict`：出错前已经写出的行保留，之后的输入不再读取，退出码是 1。

列的顺序只能通过 `--csv-columns` 控制。对象的键到达输出端时已经按字典序排好，所以不指定列时表头就是字典序。JSON 输出用的是同一份表示，要别的顺序时用 `--key-order`。

来源列由 `--with-source` 自动添加，`--csv-columns` 只管数据列：列表里出现 `source_` 开头的名字是 `Usage(2)`。数据里如果有和来源列同名的键（比如记录本身带 `source_path`），会按表格形状错误报错并停止，提示先用 `jq` 改掉这个键名。

### `--path-spec`：结构化路径匹配

按**路径结构**选择输入，而不是先递归全部文件再按内容过滤。spec 默认以当前工作目录为锚（`--root DIR` 可改），`/` 分段；段内只允许两种显式占位：

| 写法 | 含义 |
|---|---|
| `{name:re:...}` | Rust regex 片段，产生命名捕获 `name`；片段内层的命名组 `(?<sub>...)` 也是合法捕获，会一并进 `captures` |
| `{name:glob:*.txt}` | `*` / `?` 段内通配（不跨 `/`），产生命名捕获 `name` |

- 0.3.1 起**不接受** `time:` / `lit:` / 简写 `{%Y-%m-%d}` / `{\d+}`，也**不做日历或时钟合法性校验**；有效性由调用方写进 `re:` 片段。非法 spec 在打开任何目录之前返回 `Usage(2)`。
- 命名 captures 是**只读字符串元数据**：出现在 `--list` 与 `--with-source` 的 `source.captures` 里，默认**不参与流水线求值**，也不生成 `ts_fields` 之类派生字段。0.4.0 起可用 `captures()` 阶段显式把它们注入记录流（opt-in）。
- 目录结尾的 spec 不会隐式追加 `**`；必须显式写出文件段，例如 `/{file:glob:*.txt}`。
- 与位置参数 `PATH|GLOB` 互斥；可与 `--root`、`--exclude`、`--fuzzy`（后置过滤）、`--no-default-ignore`、`--sort-by CAPTURE[:num]` 组合。段级剪枝：不匹配的中间目录根本不会被进入。`--sort-by` 按命名捕获排序——`CAPTURE` 字符串比较，`CAPTURE:num` 数值比较（两侧均可解析为整数时，否则回退字符串）；修复时间戳/序号目录的字典序错序（`10min` 排在 `2min` 前）。捕获名必须是 spec 会产出的，否则在打开目录前返回 `Usage(2)`。
- 发现阶段三类异常（`read_dir` 打开失败、`ReadDir` 单条目失败、`file_type` 失败）会输出 warning 而不是静默跳过；它们是结果影响型告警，**不受 `--quiet` 压制**。
- `glob` 占位不支持字符类（`[...]`，含字面 `]`），需要时改用 `{name:re:...}`；`re:` 片段禁止顶层 `|` 与不配平括号，避免悄悄逃逸捕获组、让段级剪枝静默失效。
- captures 在 JSON 对象里按名字**字典序**输出（不是 spec 中的出现顺序）；同名捕获（含嵌套组与显式占位跨段重名）在编译期拒绝。
- 上限：全 spec 最多 64 段、32 个命名捕获，`re:` 片段里的嵌套命名组和显式占位一起计入。超出时在打开任何目录之前返回 `Usage(2)`，报错写明 `too many captures (limit 32)` 或 `too many segments (limit 64)`。文件名字段很多、放不下时，把匹配拆成两次，或只给真正要用的字段建命名组。
- `re:` 片段里可以写嵌套命名组拆文件名字段：`{file:re:.*(?<ts>\d{8}_\d{6})_(?<seq>\d+)_hidumper\.txt}` 会产出 `file` / `ts` / `seq` 三个捕获；片段内的冒号（如 `\d{2}:\d{2}`）合法。
- 转义只支持 `\{` / `\}` / `\\` 三种；其他 `\X` 保留为字面两字符。

### 输入选择：选型决策表

四种文件选择方式并行存在，按需求取一种：

| 入口 | 适用场景 | 剪枝 | 命名捕获 | 备注 |
|---|---|---|---|---|
| 位置参数 `PATH` / 目录 / `GLOB` | 名称通配、递归整目录 | 目录递归时默认忽略表 | 无 | 最通用；`--fuzzy`/`--exclude` 做后置过滤 |
| `--path-spec` | 路径**结构**带语义（时间戳目录/服务名离散），要段级剪枝 | 段级（不匹配目录不进入） | 有（`re:`/`glob:`） | 与位置参数互斥；目录尾不追加 `**` |
| `--path-regex REGEX` | 需要**跨段/全路径**正则过滤，不要结构化捕获 | 无（后置过滤） | 无 | 可重复，全匹配 AND；与 `--exclude`/`--fuzzy` 组合 |
| `--root DIR` | 把发现的基准目录换到别处：相对位置参数与 `--path-spec` 都以它为锚 | 随所搭配的入口 | 无 | 绝对位置参数不受影响；可与 `--path-spec` 同用 |

`--path-spec` 优先于 `--path-regex`：做结构化段匹配时用前者（有剪枝与 captures）；做轻量正则后置过滤时用后者。

```powershell
ux --path-spec 'data/{ts:re:\d{4}-\d{2}-\d{2}T\d{2}-\d{2}-\d{2}}_SRRG/render_service/{mins:re:\d+}min/hidumper/txt/{file:glob:*.txt}' --list
```

退出码：`0` 成功（含零匹配）、`1` 输入/解析/求值/输出错误、`2` 参数或编译错误。判定按 **I/O 方向**而非错误变体：**输出侧** `AppError::Io(BrokenPipe)`（例如 `| head` 提前关闭）视为正常终止并退出 0（不写诊断）；**输入侧**的读操作一旦报错就是 `runtime(1)` 并输出诊断。注意上游命令提前退出不属于「读操作报错」：它只是关闭管道，`ux` 读到的是 EOF，会照常处理已读到的完整记录并退出 0，只有最后一条记录被截断时才报错。上游是否失败要靠 shell 的 `pipefail` 或改用文件输入来判断。详细字段见下节。

注意两种「没文件」的退出码**不同**：`--path-spec` 零匹配是「输入有效但路径没命中」→ `rc=0` + `no input files matched` warning；位置参数指向**不存在的路径**是输入错误 → `rc=1` `runtime`。`processed N file(s), 0 results` 是第三种情况：文件打开了、没有出错，但流水线一条结果都没产出。脚本按退出码分支时需区分「spec 没命中」与「路径打错了」。

**空结果应当算失败时，加 `--require-match`**：没有任何结果就退出 1，stderr 是 `{"code":"no_match","exit_code":1,...}`。它不区分空结果的原因：没有命中任何文件、stdin 读到 EOF 时一条记录都没有、或流水线没有产出，都算失败；`--list` 的清单为空同样退出 1。输入来自管道时尤其有用：上游命令什么都没写就退出，`ux` 看到的只是 EOF，只有这个开关能把这种情况变成失败。

## 面向开发者与 Agent 的稳定契约

CLI 会被脚本、CI 与 LLM 生成的命令直接调用。下列行为是**跨版本稳定保证**：

| 关注点 | 保证 |
|---|---|
| stdout | 只承载数据；`--output-format jsonl` 每行一个紧凑 JSON，`--output-format json` 单个数组，`--output-format text` 原样文本；`--list` 输出输入清单 JSONL |
| stderr | 每条诊断一行；`--error-format json` 时每行都是可解析的 JSON 对象；`--quiet` 只压制**非结果影响** warning，错误必出，结果影响 warning 照出 |
| 退出码 | `0` 成功（含零匹配）、`1` 运行期错误、`2` 参数/编译错误；`Runtime(String)` 包裹的读错误为 1。`catch_unwind` **无条件**把主线程 unwind panic 收敛为 `1` 的结构化 `runtime` 诊断；`--error-format json` 模式额外安装空 panic hook，保证 stderr 只有结构化诊断。库直调 `run()` 同样收敛，但不继承该进程级 hook，调用方需自行管理 |
| 顺序 | 文件按归一化相对路径字典序串行处理；`--list` 顺序与实际处理顺序一致，多次调用字节级稳定 |
| 输入 | 无路径默认读 stdin；stdin 是终端且未显式给 `-` 时返回 `Usage(2)` 并提示，避免自动化进程挂起；`--no-stdin` 可彻底禁用 |

以下条目是**当前版本行为（0.4.0 已定型）**：

| 关注点 | 行为 |
|---|---|
| BrokenPipe | 按 I/O 方向区分：输出侧 `AppError::Io(BrokenPipe)` 为 0 且不写诊断（正常终止）；输入侧读失败为 `runtime(1)` 并输出诊断 |

结构化诊断示例（stderr，每行一个对象）：

```json
{"code":"usage","exit_code":2,"message":"--with-source and --output-format text are mutually exclusive; ..."}
{"code":"eval","exit_code":1,"message":"<stdin> (record 1): stage `jq`: boom","line":null,"path":null,"record":1,"stage":"jq"}
{"code":"eval","exit_code":1,"message":"logs/a.jsonl:2 (record 2): stage `csv`: record has a key that is not in the header: `extra`; give every record the same keys, or list the columns with --csv-columns","line":2,"path":"logs/a.jsonl","record":2,"stage":"csv"}
{"code":"limit_exceeded","exit_code":1,"message":"--max-results (1) exceeded: refusing to silently truncate output"}
{"code":"no_match","exit_code":1,"message":"--require-match: no results (1 file opened)"}
{"code":"warning","exit_code":0,"message":"no input files matched; add --require-match to make an empty result fail"}
```

`code` 取值：`query` / `usage` / `eval` / `runtime` / `limit_exceeded` / `no_match` / `io` / `warning`。前七类对应失败，`warning` 不表示失败；`eval` 额外提供 `stage` / `path` / `line` / `record`。`--output-format csv` / `tsv` 的表格形状错误也是 `eval`：`stage` 为 `csv` 或 `tsv`，并让整个运行立即停止。与某个输入有关的 `warning`（空文件、编码回退、二进制跳过、格式不兼容、遍历失败）带 `path`（正斜杠；stdin 为 `null`），不需要从 `message` 里解析路径。字段只会追加，不会重命名。文本模式保持历史的 `ux: ...` 单行格式，脚本可按需切换。

推荐的 Agent 调用姿势：

```powershell
# 1. 确认输入集：不需要 -e，不打开文件内容
ux --list .\logs\

# 2. 压掉非结果影响的 warning + 结构化错误，stdout 可直接按 JSONL 解析
ux --quiet --error-format json --input-format jsonl -e 'jq(select(.level == "ERROR"))' .\logs\

# 3. 依据退出码与 stderr 的 code 决定重试（query/usage 改参数，runtime/io 查数据）

# 4. 输入来自管道、或空结果必须算失败：加 --require-match，空结果退出 1（code no_match）
ux --require-match --error-format json --input-format jsonl -e 'jq(select(.level == "ERROR"))' .\logs\
```

`rc=0` 且 stdout 为空**不等于抽取失败**，按 stderr 与上下文判断：

| stderr | 含义 | 建议动作 |
|---|---|---|
| 空 | stdin 读到 EOF 且没有记录匹配。如果输入来自管道，这也可能是上游命令失败后什么都没写：EOF 和上游失败在 `ux` 这边无法区分 | 复核表达式与输入格式（显式 `--input-format jsonl`、HTML 隐式 `<tbody>` 等）；需要确定性时改用文件输入、shell 的 `pipefail`，或加 `--require-match` 让空结果直接失败 |
| `no input files matched` | glob / 目录 / `--path-spec` 没命中 | 用 `ux --list` 复核输入集 |
| `no input files left after --fuzzy/--path-regex filtering` | 发现的文件被后置过滤全部滤掉 | 去掉过滤条件跑 `ux --list`，再检查 `--fuzzy` / `--path-regex` |
| `binary input skipped` / `incompatible` | 文件被跳过 | 按需加 `--force-text` 或调整首阶段 |
| `empty file (no records)` | 文件被打开但零字节，不产生任何记录（空 stdin 不警告） | 与 `--list` 清单对账时把该文件记为「空」而非「缺失」 |
| `assumed GB18030` | 编码回退 | 显式 `--encoding` 更稳 |
| `processed N file(s), 0 results` | 打开了 ≥1 个文件（无错误）但产物 0 条 | 与「真零匹配」区分：复核表达式 / `--input-format`；这本身就是零匹配的信号 |

这三条警告的末尾都会写明补救办法：加上 `--require-match`，空结果就以退出 1 结束。已经加了 `--require-match` 时，警告不再重复提示。

`--quiet` 只隐藏**非结果影响**的 warning：像 `assumed GB18030`、`--compact only affects --output-format json`、`duplicate --ns` 这类。改变结果集的 warning（`no input files matched` / 跳文件 / 空文件 / 零匹配汇总）**仍会输出**，所以依赖退出码又需要知道「文件是否被跳过/是否真零匹配」时可以放心加 `--quiet`。输入侧管道破裂现在是 `runtime(1)` 诊断（见「稳定契约」表），不再以「空 stderr + 空 stdout」的形态出现。

容易误判的点：

- `--help` / `--version` / `--completions` 的 stdout 是给人或 shell 看的，不是数据。
- `--output-format json` 与 `slurp()` 会在写第一个字节前缓存全部结果；大输入用 `--output-format jsonl`。`--output-format json` 叠加 `slurp()` 时，数组元素本身也是数组（双层）。
- `--max-results` 触顶是错误（退出 1），不是静默截断；此时 `--output-format json` 不会输出残缺数组。注意它限制的是**输出端记录数**，不是流入 `slurp()` 的输入数——`slurp()` 先吃进全部输入再产出 1 条聚合结果，因此 `--max-results` 无法截断 slurp 的输入。
- `record` 与 `line` 在 `--input-format text` 的 lines 模式下恒相等（逐行即逐记录，空行也算一条）。`--text-mode raw` 把整份输入当作一条记录（`record` 为 1，`line` 为 `null`）。`split()` 切出的片段都继承来源记录的 `record`/`line`，所以同一行切出的多个片段这两个字段相同。
- 非 strict 模式下单文件出错仍会继续处理其余文件，`rc=1` 且前面已产出的 jsonl/text 结果保留；`--output-format json` 失败时不输出部分聚合数组。两类错误例外，不管有没有 `--strict` 都立即停止整个运行：`--max-results` 触顶，以及 csv/tsv 的表格形状错误（见「CSV / TSV 输出」）。
- XPath 表达式里的前缀必须用 `--ns PREFIX=URI` 绑定；**URI 会与文档命名空间 URI 匹配**，表达式前缀可与文档前缀不同。未绑定前缀现在是编译期 `Query(2)`，不会崩溃。
- HTML 由 `html5ever` 容错解析：会插入隐式 `<tbody>`，并把元素/属性名折叠为小写，`//table/tr`、`//A` 可能静默零匹配。
- Windows Git Bash / MSYS2 会把 `//a` 改写成 UNC 路径，见「已知限制」。

## 流式与缓冲

默认使用 64 KiB 输出缓冲，在 `finish` 或缓冲满时刷新。stdout 是终端时自动逐条刷新；管道场景若需要在 EOF 前看到输出，显式加 `--line-buffered`。`--output-format json` 与 `slurp()` 本身放弃流式。长驻管道（如 `tail -f`）务必显式加 `--line-buffered`，否则会被误判为「无输出」。

```powershell
tail -f app.log | ux --line-buffered --input-format text --output-format text -e 're(r"ERROR: (?<m>.*)") | jq(.m)'
```

## 样本与冒烟测试

`sample/` 是可直接喂给 CLI 的固定夹具，不依赖网络或临时目录：

| 目录 | 内容 |
|---|---|
| `basic/` | 9 种输入格式各一份标准样本（JSON、JSONL、YAML、TOML、XML、HTML、CSV、TSV、text/log） |
| `edge/` | BOM、GB18030、UTF-16LE/BE、CRLF、空文件、空行 Origin、大整数、多文档 YAML、CSV 引号、坏 XML、二进制、超长行、无扩展名、`split()`、HTML 容错树形、XML 命名空间 |
| `discover/` | 目录排序、默认忽略目录剪枝（`node_modules/`、`target/`）、glob、fuzzy |

```powershell
python sample/generate.py            # 重建全部夹具（含非 UTF-8 与二进制文件）
python sample/smoke.py               # 对 release 二进制跑 55 条断言
python sample/smoke.py --only encoding
python sample/smoke.py --ux .\target\debug\ux.exe
python sample/export_cases.py        # 重建人工抽样检查清单 sample/CASES.md
python sample/export_cases.py --check
```

`sample/CASES.md` 是同源自 `smoke.py` 生成的**人工抽样检查清单**：55 条用例的可复制命令、检查点、预期退出码 / stdout / stderr，以及 41 个夹具的原文与字节特征。人工抽样时按分组勾选即可；CI 用 `--check` 保证清单不与断言漂移。

`smoke.py` 通过 subprocess 直接调用 `ux`（不经过 shell），因此不受 MSYS2 的 `//a` 路径转换影响；CI 在 `cargo build --release` 之后自动运行它。`CASES.md` 里的 bash 命令在 Git Bash 下执行前需 `export MSYS2_ARG_CONV_EXCL='*'`，清单内已注明。

CI 固定 Rust 1.88（含 rustfmt / clippy）。仓库的 `rust-toolchain.toml` 钉住了 1.88.0，rustup 会自动安装并切换，所以直接运行即可，不需要再写 `+1.88.0`：某些 lint 只在 1.88 报（例如 `clippy::uninlined_format_args`），用更新的 stable 本地通过不代表 CI 通过。

```powershell
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --all-targets --locked
```

改动了测试数量或 `.agents/skills/` 下的文件时，用下面两条命令刷新对应的受控产物。CI 会逐项校验，不一致就失败：

```powershell
python .github/scripts/check_test_count.py --write     # 刷新 docs/cli-design.md 里的测试表
python .github/scripts/check_skill_zip.py --write      # 重建 dist/ux-extract.zip
```

输出文本或格式发生有意变化时，`tests/snapshot.rs` 的逐字节快照会失败。先确认变化确实是想要的，再重新生成，并像审代码一样审一遍 diff：

```powershell
$env:UX_BLESS='1'; cargo test --test snapshot; Remove-Item Env:\UX_BLESS   # PowerShell
UX_BLESS=1 cargo test --test snapshot                                        # bash
```

性能由 `perf/bench.py` 测量：它在固定输入上运行 release 二进制，覆盖 10 个典型场景，每个场景取 5 次中最好的一次。

**GitHub Actions 对每个提交完整测量一次**（`.github/workflows/performance.yml`）：普通提交由推送触发，打了 tag 的提交由 tag 的推送触发。CI 机器每次的快慢差别很大，单看一次的数字说明不了问题，所以它在同一个任务里构建上一个版本和当前版本，让两个二进制交替运行，只用这个差值判断快慢：当前版本比上一个版本慢超过 20% 时，这次运行会失败。

打 tag 时，测量结果会自动提交回仓库，来源标记为 `github-ubuntu-latest`。每个版本因此都有一条来自同一种 CI 环境的记录，可以在版本之间直接比较。汇总表是 `docs/performance.md`。

```powershell
python perf/bench.py                                      # 在本机测量并打印
python perf/bench.py --record                             # 可选：在本机记录当前版本，来源标记为 local
python perf/bench.py --compare <旧记录> <新记录>            # 对比两份记录，来源不同时会提示
python perf/bench.py --baseline <旧版本的二进制>            # 在同一台机器上交替测量两个二进制
```

数字只在产生它的那台机器上有意义，汇总表里不同来源的列不能直接比较。判断一次改动是变快还是变慢，用 `--baseline`，它不受机器差异的影响。

## 发布流程

版本由 tag 驱动的 GitHub Actions（`.github/workflows/release.yml`）发布，不需要本地上传二进制：

```powershell
python .github/scripts/check_release_version.py     # tag / manifest / 文档 / 二进制一致性
git tag v0.6.0
git push origin v0.6.0                              # 推送 v* tag 触发 Release 和 Performance 两个 workflow
```

推送 tag 之后，Performance workflow 会测量这个版本，并把记录提交回 master。同一个提交不会再跑第二遍：CI 只在 master 的推送和 PR 上运行，Performance 在提交已经打了 tag 时会跳过 master 那一次。

推送 `v*` tag 时（也可用 `workflow_dispatch` 指定 tag 重跑），workflow 用 Rust 1.88 在 Linux x86_64、Windows x86_64、macOS x86_64 / arm64 四个 runner 上执行 `cargo build --release --locked --target ...`；`.github/scripts/check_release_version.py` 先校验 `Cargo.toml`、`Cargo.lock`、`fuzz/Cargo.lock`、`CHANGELOG.md`、`README.md`、`docs/cli-design.md` 与 `ux --version` 全部对齐，随后 `.github/scripts/package_release.py` 打包为 `ux-<version>-<target>.tar.gz` / `.zip`。包内含 `ux`（Windows 为 `ux.exe`）、`README.md`、`LICENSE`、`CHANGELOG.md` 与 `docs/`。发布 job 会重算每个包的哈希、生成 `SHA256SUMS`、核对四个平台产物齐全，再把 CHANGELOG 中该版本的说明作为 Release 正文一并发布。

下载后先对照 `SHA256SUMS` 中的同名条目校验压缩包哈希（Linux `sha256sum <file>`、macOS `shasum -a 256 <file>`、Windows `Get-FileHash -Algorithm SHA256 <file>`），再解压使用。同一脚本也可在本地打包：`python .github/scripts/package_release.py --version 0.6.0 --target x86_64-pc-windows-msvc --binary target/release/ux.exe --format zip`。

## 已知限制

- `regex` crate 无回溯引用、无 lookaround。
- CSV 字段一律字符串，数值比较前先 `jq(.n |= tonumber)`。
- XPath 1.0 不承诺完整兼容；只保证实测过的函数与轴。
- `slurp` 的 `--with-source` 只保留第一条来源；两者同用时 `ux` 会输出一条 warning 提醒这一点。
- `--input-format auto` 会把无扩展名的 JSONL 误判为 JSON，需显式 `--input-format jsonl`；报错末尾会给出这个提示。反过来把一个多行 JSON 文档按 JSONL 读，报错会提示 `--input-format json`。
- `--skip-incompatible` 只判断首阶段与源文件类型；阶段链中段的类型不匹配仍是错误。
- HTML 容错树会插入隐式 `<tbody>` 并折叠标签/属性名为小写，表达式需按实际 DOM 写。
- Windows Git Bash / MSYS2 会把 `-e` 里的 `//a`、`//b:book` 当 UNC 路径改写，导致 XPath 静默零匹配。执行前设 `MSYS2_ARG_CONV_EXCL='*'`，或改用 PowerShell。这是 shell 的参数转换，不是 `ux` 的解析问题。
- DSL 括号嵌套最多 128 层，超限时报错退出 2（不崩溃、不静默截断）；限制只针对嵌套深度，不影响长正则或长 jq filter。
- `--path-spec` 只做段级结构匹配：不做跨段通配，也不提供 `--max-files` 或提取提示（hint）；按 captures 排序用 `--sort-by CAPTURE[:num]`（见上文）。`re:` 片段内嵌套命名组拆文件名字段自 0.4.0 起可用（见上文）。manpage 未随发行提供，可用 `--help` 与 `--completions` 替代。

完整契约与 ADR 见 `docs/cli-design.md`；路径匹配的段级剪枝与夹具证据见 `docs/path-spec-design.md`；变更记录与版本路线见 `CHANGELOG.md`。

## 0.4.0 能力边界与既设方向

| 项 | 决定 |
|---|---|
| `--path-regex` / `--root` | **已实现（本轮）**，与 `--path-spec` **并存**，不替换；选型决策表见下 |
| captures 求值注入 | **已实现（本轮）**：新增 `captures()` 阶段，显式 opt-in；默认仍只读 |
| `slurp()` / `--output-format json` | **保留，不废弃** |
| 嵌套命名组进 captures | **已实现（本轮）**：`re:` 片段内的 `(?<sub>...)` 一并产出捕获；跨段同名编译期拒绝。原计划的「子捕获 + basename 阶段」由本项覆盖 |
| 提取提示（hint） | **不做** |
| 库接口 | **不承诺稳定库 API、不发布库文档**：`pub` 项（`run` / `parse_pipeline` / `cli`）仅用于内部分层与测试，稳定契约只有 CLI |
| BrokenPipe 按输入/输出侧区分 | **已实现（本轮）**：输入侧读错输出 `runtime(1)` 诊断，不再静默返回 0；输出侧 `BrokenPipe` 退出 0 且不写诊断 |

## Agent Skill

随仓库提供 `ux-extract` skill（`.agents/skills/ux-extract/`），教 Agent 用 `ux` 做本地信息抽取：预检、`--list` 先定输入集、九阶段流水线组装、结构化诊断与退出码解读。`.agents/skills/` 是 [Agent Skills 开放规范](https://agentskills.io)约定的**跨客户端通用目录**：遵循规范的 Agent（Claude Code、Codex、Amp、CodeBuddy 等）都会扫描 `~/.agents/skills/`（用户级）与 `<project>/.agents/skills/`（项目级）。

### 下载与安装

把下面整块复制给 Agent，或者自己照着做。它只说明下载什么、从哪里下载、怎么校验、怎么安装和验证，下载工具由执行者自选，所以 Windows、Linux、macOS 用的是同一份：

```text
任务：安装 ux 和 ux-extract skill，并确认两者都能用。

一、下载（都来自 GitHub Releases，下载方式自选）
发布页：https://github.com/javenleeCH/uniEtract/releases/latest
        要钉住版本，把下面地址里的 latest/download 换成 download/v<版本号>，
        例如 https://github.com/javenleeCH/uniEtract/releases/download/v0.6.0/
1. ux-extract.zip —— skill 的压缩包，文件名固定
   https://github.com/javenleeCH/uniEtract/releases/latest/download/ux-extract.zip
2. SHA256SUMS —— 校验文件，文件名固定
   https://github.com/javenleeCH/uniEtract/releases/latest/download/SHA256SUMS
3. ux 的预编译包 —— 按当前系统选一个。<版本号> 是发布页上不带 v 的版本号，例如 0.6.0
   Windows x86_64        ux-<版本号>-x86_64-pc-windows-msvc.zip
   Linux x86_64          ux-<版本号>-x86_64-unknown-linux-gnu.tar.gz
   macOS Intel           ux-<版本号>-x86_64-apple-darwin.tar.gz
   macOS Apple Silicon   ux-<版本号>-aarch64-apple-darwin.tar.gz
   地址：https://github.com/javenleeCH/uniEtract/releases/download/v<版本号>/<文件名>
   列表里没有的系统或架构，从源码安装，见 README 的「安装」一节。
校验：每个下载文件的 SHA256 都要与 SHA256SUMS 里同名条目一致，不一致就不要安装。

二、安装
1. ux：解压预编译包，把里面的 ux（Windows 上是 ux.exe）放到 PATH 里的某个目录。
2. skill：解压 ux-extract.zip 得到 ux-extract/ 目录，用 Python 3.8 或更高版本运行其中的安装脚本
   （部分系统上命令是 python3）。
   python <解压路径>/ux-extract/scripts/install.py             装到 ~/.agents/skills/ux-extract，所有项目可用
   python <解压路径>/ux-extract/scripts/install.py --project    或装到当前目录的 .agents/skills/ux-extract
   python <解压路径>/ux-extract/scripts/install.py --target DIR 或装到 Agent 自己的 skills 目录
   已经装过、要覆盖时加 --force；要卸载时加 --uninstall。
   没有 Python 时：把 ux-extract/ 整个目录复制到 Agent 的 skills 目录下，目录名保持 ux-extract。

三、验证（两条都要通过）
   ux --version                                   能输出版本号，例如 ux 0.6.0
   python <skill 安装目录>/scripts/ux_probe.py    期望输出 {"ok": true, ...}
   安装脚本结束时也会自己运行一次预检，看到 PREFLIGHT: {"ok": true, ...} 即为成功。
```

安装脚本的参数：

| 用法 | 结果 |
|---|---|
| 不带参数（等价 `--user`） | `~/.agents/skills/ux-extract/`，全项目可用 |
| `--project` | `<当前目录>/.agents/skills/ux-extract/`，随仓库共享 |
| `--target DIR` | 装进任意识别 `SKILL.md` 的 Agent 原生根目录 |
| `--force` / `--uninstall` | 覆盖已装副本 / 卸载 |

Agent 只认自己原生路径时用 `--target`，例如 Claude Code：

```bash
python3 ux-extract/scripts/install.py --target ~/.claude/skills
```

安装完成后重启或刷新 Agent，对它说「用 ux 从这个日志目录里抽出所有 ERROR 消息」即可触发。`ux` 不是 skill 的安装前置，但执行抽取任务前需要它。
### 反馈与提问（Agent 优先）

skill 要求 Agent **不要绕过工具缺陷**：跑完 `ux_probe.py`、查过 `--help` 与 `references/cli-contract.md`、用 `--list` 确认输入集、再看 `--error-format json` 的 `code` 之后仍无法解释，就用自带脚本提交报告，而不是自己猜或静默换写法：

```powershell
python "$HOME/.agents/skills/ux-extract/scripts/ux_feedback.py" report --kind bug `
  --title "re() named group returns only the first match" `
  --command "ux -e ..." --expected "..." --actual "..." --probe

python "$HOME/.agents/skills/ux-extract/scripts/ux_feedback.py" report --kind question --title "..."
```

- 可复现缺陷 → GitHub Issue（自动带 `agent-report` 标签）；语义/边界疑问 → Q&A Discussion。
- 先 `search --query TEXT` 查重；`--dry-run` 预览；无网络或无 `gh` 时报告落到 `.ux-feedback/outbox/` 并打印提交命令（退出码 `3` = 已生成未提交）。已经写好整段报告时用 `--raw-body -`（或 `--body-file -`）从 stdin 一步提交，环境信息自动追加。
- 报告公开可见：只放最小合成样例，不含密钥、客户数据或完整业务日志。

维护侧用 `.github/scripts/feedback_inbox.py` 增量检索：`python .github/scripts/feedback_inbox.py` 只列出上次水位之后新增或有新回复的 Issue/Discussion，`--mark-seen` 推进 `.ux-feedback/state.json`，`--format json` 供脚本消费。通道、分派与关闭标准见 `docs/feedback-loop.md`。

完整安装说明见 `.agents/skills/ux-extract/INSTALL.md`（随 zip 分发）。
