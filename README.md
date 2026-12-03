# ux — UniExtract

把 jq、XPath、正则放进同一条记录流的 Rust CLI。单二进制，不依赖外部 `jq` 或 shell，运行时无需外部 C 库。

`ux` 是 **map 优先、流式逐条** 的抽取工具：每条记录独立经过一条阶段流水线，跨记录聚合只有 `slurp()` 一个入口（放弃流式，内存与记录数成正比）。`jq()` 阶段由 jaq 求值，是 jq 的子集。大数据的分组 / 关联统计请落盘后交给真正的引擎（jq / DuckDB / Spark 等）。

## 安装

预编译包覆盖 Linux x86_64、macOS x86_64 / arm64 和 Windows x86_64，在 [GitHub Releases](https://github.com/javenleeCH/uniEtract/releases/latest) 下载，对照 `SHA256SUMS` 校验后解压，把 `ux` 放进 PATH。具体地址与校验步骤见文末「Agent Skill」的安装块。

从源码安装需要 Rust 1.100+（`rust-toolchain.toml` 已钉住 1.100.1，rustup 会自动切换）：

```powershell
cargo install --path .           # 装到 ~/.cargo/bin/ux
ux --version                     # ux 0.6.0
ux --completions powershell      # 补全脚本输出到 stdout：bash / zsh / fish / powershell / elvish
```

MIT 许可见 `LICENSE`。

## 快速开始

在仓库根目录运行，输入都在 `sample/` 下，注释是实际输出：

```powershell
'{"id":1}', '{"id":2}' | ux --input-format jsonl --output-format text -e 'jq(.id)'   # 读 stdin，输出 1 / 2

# JSON 取字段 → 正则命名捕获 → 取值（输出 42 / 7 / 99）
ux --output-format text -e 'jq(.users[].msg) | re(r"user=(?<id>\d+)") | jq(.id)' sample/basic/users.json

# HTML 链接 → 属性 → 正则（输出 example.com / example.org）
ux --output-format text -e 'xpath("//a") | attr("href") | re(r"^https://(?<host>[^/]+)") | jq(.host)' sample/basic/page.html

# 日志逐行流式抽取（输出 disk full / connection reset）
ux --input-format text --output-format text -e 're(r"ERROR: (?<message>.*)") | jq(.message)' sample/basic/app.log

# JSONL 过滤（输出 2）
ux --input-format jsonl --output-format text -e 'jq(select(.level == "ERROR")) | jq(.n)' sample/basic/events.jsonl

# 聚合：先 slurp() 成数组，再用 jq（输出 3）
ux --input-format jsonl --output-format text -e 'slurp() | jq(length)' sample/basic/events.jsonl

# 分组统计（输出 [{"count":1,"level":"ERROR"},{"count":2,"level":"INFO"}]）
ux --input-format jsonl -e 'slurp() | jq(group_by(.level) | map({level: .[0].level, count: length}))' sample/basic/events.jsonl

# 目录递归 + 模糊过滤 + 跳过不兼容文件（输出 db.prod）
ux --fuzzy prodconfig --skip-incompatible --output-format text -e 'jq(.database.host)' sample/discover

# CSV 抽表：一个对象一行，列顺序由 --csv-columns 指定（输出 id,name / 1,alice / 2,bob / 3,carol）
ux --output-format csv --csv-columns id,name -e 'jq(.users[])' sample/basic/users.json

# 先确认输入集，再带结构化诊断抽取
ux --list sample/basic
ux --error-format json --input-format jsonl -e 'jq(select(.level == "ERROR"))' sample/basic/events.jsonl
```

分组、求和等更多聚合写法见 `.agents/skills/ux-extract/references/recipes.md`。

## Shell 与 `--args-file`

`ux` 不依赖 shell，但参数要先经过 shell 才能到达 `ux`，而每种 shell 对引号、反斜杠的规则不同。最稳的做法是把参数写进文件，shell 只经手一个路径：

```text
# job.args：一行一个参数，原样读取；空行和以 # 开头的行忽略
--input-format
text
--output-format
csv
--csv-columns
name,pss
-e
re(r"^\s*(?<name>jemalloc \w+):\s+(?<pss>\d+)")
C:\logs with space\memory.txt
```

```powershell
ux --args-file job.args                # 文件里的参数在原位展开
ux --args-file job.args extra.log      # 可以和命令行上的其他参数混用
```

同一个选项在文件里和命令行上各出现一次会报 `cannot be used multiple times`，不会静默覆盖。文件内容不经任何转义或路径转换，`"`、`\d`、`//a` 都按字面到达 `ux`。编码为 UTF-8（可带 BOM）或带 BOM 的 UTF-16（PowerShell 5.1 的 `Out-File`、`>` 默认写出的就是后者）；也接受 `--args-file=PATH`。文件里不能再出现 `--args-file`，裸 `--` 之后的内容不展开；文件读不到或编码不对同样是 `Usage(2)`，在读取任何输入之前报出。

直接在命令行上写时，各 shell 的规则：

| Shell | 做法 |
|---|---|
| bash / zsh / pwsh 7+ | 用单引号包住整个 `-e`，里面照写 `r"..."` |
| Windows PowerShell 5.1 | 不转义参数里的 `"`，`re(r"...")` 会被拆坏（`invalid pipeline at byte 0`）；把 `"` 写成 `\"`，或改用 `--args-file` |
| cmd.exe | `\"` 在它看来是「引号结束」，后面的 `<`、`\|` 会被当成重定向和管道，含 `"` 的 `-e` 基本写不对；用 `--args-file` |
| Git Bash / MSYS2 | 同 bash；但会把 `//a` 改写成 UNC 路径：设 `MSYS2_ARG_CONV_EXCL='*'`，或用 `--args-file` |

## 流水线阶段

`-e` 接一条用 `|` 串起来的阶段链，每个阶段对上游的每条记录做 map：

| 阶段 | 接受 | 输出 |
|---|---|---|
| `jq(FILTER)` | Data / Text | JSON 字符串回落 Text，其余 Data |
| `xpath(EXPR)` | Node | nodeset 展开为 Node；字符串 / 数字 / 布尔为 Text / Data |
| `re(PATTERN)` | Text | 无捕获组：完整匹配 Text；有捕获组：含 `"0"` / `"1"` / 命名键的 Data 对象 |
| `tostring()` | 任意 | string-value / 原样 / 紧凑 JSON → Text |
| `attr(NAME)` | 元素或属性 Node | 属性值 Text（缺失则 0 条） |
| `split(PATTERN)` | Text | 按正则切分的 Text 片段，空片段丢弃、不 trim |
| `slurp()` | 任意 | 所有输入收敛为一个 Data 数组；至多一个，跨文件全局 |
| `captures()` | 任意 | `--path-spec` 的 captures 对象 → Data（不用 path-spec 时为 `null`） |
| `check(FILTER)` | Data / Text | 断言每条记录满足 FILTER（jq 真值）；通过则原样传递，失败为 `eval(1)` |

- `re()` 带捕获组时，每次匹配产出 `"0"`（完整匹配）、`"1"` / `"2"` …（编号组）与命名键；没参与匹配的组为 `null`，按命名键取值更稳。带捕获组的 `re()` 产出的是对象，后面要再接 `re` / `split` 时先用 `jq(.name)` 取出字符串（jq 的字符串结果回落为 Text）；`tostring()` 给出的是整个对象的紧凑 JSON。
- 参数字符串支持 `r"..."` / `r#"..."#` 原始字符串（任意井号数）与 `\n \r \t \\ \' \"` 转义。管道符只在括号深度为 0 且不在字符串内时切分，所以 `jq(.a | .b)` 不会被误拆。参数里可以换行，适合写带注释的 `(?x)` 正则。
- 编译期会做类型上界检查：`slurp() | xpath(...)`、`re(r"(?<x>a)") | re(r"b")` 这类确定不可能的组合在读取输入前报错（退出 2）；运行期仍有值级类型检查。
- `captures()` 是替换而非合流：它丢弃上游记录，只输出 captures 对象。
- DSL 语法由 `src/dsl.pest` 描述，括号嵌套最多 128 层。

### `jq()` 阶段与 jq 的差异

常用的路径、字符串、正则、数学、时间、聚合、赋值、`reduce` / `foreach`、`label` / `break` 和解构语法都可用。实测到的差异：

| 方面 | jq | `ux` 的 `jq()` |
|---|---|---|
| 参数 | `-e` 是 `--exit-status`，`-s` 是 `--slurp`，`-f` 从文件读表达式 | `-e` 是管道表达式；聚合用 `slurp()` 阶段；没有 `-f` |
| 顶层 `\|` | jq 自己的管道 | 分隔 `ux` 的阶段；jq 自己的管道写在括号里，如 `jq(.a \| .b)` |
| 字符串结果 | JSON 字符串 | 文本值：`--output-format jsonl` 输出 `"x"`，`--output-format text` 输出不带引号的 `x` |
| 对象键序 | 保留输入顺序 | 一律字典序；`--key-order z,a` 让列出的键排在最前，其余键仍按字典序跟在后面 |
| `infinite` / `nan` | 一个极大的数 / `null` | 一律输出 `null` |
| `from_entries` | 接受 `key` / `k` / `name` 等简写 | 只认 `key` / `value`；`k` / `v` 写法会把键丢成 `null` |
| `debug` / `stderr` | 写到 stderr | 不产生任何输出，值原样通过 |
| 跨记录 | `input` / `inputs` 读取后续输入 | 没有；跨记录先 `slurp()` |
| 退出码 | 最后一条输出为 `null` / `false` 时是 1 | 只有 0 / 1 / 2，零匹配是 0 |

不支持（编译期 `query`，退出 2）：`@csv` `@tsv` `@base32` `@base32d` `ascii`、`input` `inputs` `input_filename` `input_line_number`、`$ENV`（`env` 可用）`$__loc__` `builtins`、`leaf_paths` `tostream` `truncate_stream`、`toarray` `isvalid` `getpath/2` `ldexp` `have_decnum` `have_literal_numbers` `date` `dateadd`。

## 输入与输出

- **格式**：JSON、JSONL / NDJSON、YAML（多文档）、TOML、XML、HTML、text / log、CSV / TSV。`--input-format auto` 先按扩展名，未知扩展名只嗅探 JSON 与 HTML / XML，其余按文本；YAML / TOML / CSV / JSONL 请显式指定。
- **编码**：`--encoding utf-8|utf-16le|utf-16be|gbk|gb18030|auto`，默认 `utf-8`。BOM 会被剥离；`auto` 回退 GB18030 时会在 stderr 说明。
- **输出**：`--output-format jsonl`（默认，每行紧凑 JSON）、`text`（原样文本）、`json`（聚合成数组，默认缩进 2 空格，`--compact` 关闭）、`csv` / `tsv`（见下文）。换行恒为 LF，对象键一律按字典序输出。
- **溯源**：`--with-source` 在 JSON 输出下把每条结果包成 `{value, source:{path,line,record}}`，在 CSV / TSV 下变成每行最前面的来源列；与 `--output-format text` 互斥。`source.path` 与 `--list` 的 `path` 一致使用 `/` 分隔符，可直接对账。
- **体积**：`--max-input-size`（整文档，默认 256MiB）、`--max-record-size`（单行 / 单记录 / 切分片段，默认 8MiB），`0` 表示不限，恰好等于上限时通过。
- **条数**：`--max-results N` 在第 N+1 条时报错退出 1，立即终止、不静默截断。
- **流式**：默认 64 KiB 输出缓冲，stdout 是终端时自动逐条刷新；长驻管道务必显式加 `--line-buffered`，否则会被误判为「无输出」：

  ```powershell
  tail -f app.log | ux --line-buffered --input-format text --output-format text -e 're(r"ERROR: (?<m>.*)") | jq(.m)'
  ```

  `--output-format json` 与 `slurp()` 会在写出第一个字节前缓存全部结果，大输入用 `jsonl`。

### 选择输入文件

| 入口 | 适用场景 | 剪枝 | 命名捕获 |
|---|---|---|---|
| 位置参数 `PATH` / 目录 / `GLOB` | 名称通配、递归整目录 | 目录递归时默认忽略 `.git` / `target` / `node_modules` 等 | 无 |
| `--path-spec` | 路径**结构**带语义（时间戳目录、服务名） | 段级：不匹配的目录不进入 | 有（`re:` / `glob:`） |
| `--path-regex REGEX` | 跨段 / 全路径正则过滤 | 无（后置过滤） | 无 |
| `--root DIR` | 把发现基准目录换到别处 | 随搭配的入口 | 无 |

- 目录递归用 `--exclude GLOB`、`--no-default-ignore`、`--max-depth` 控制范围；`--fuzzy QUERY` 是后置过滤，不做目录剪枝。`--path-regex` 可重复，全匹配 AND，可与 `--exclude` / `--fuzzy` 组合。
- 处理永远串行，顺序按相对路径字典序。`--list`（别名 `--dry-run`）只输出待处理清单（每行 `type` / `path`，及可确定时的 `format`）而不读文件，顺序与实际处理一致。
- `-` 表示 stdin；不给路径时默认读 stdin，stdin 是终端且未显式给 `-` 时返回 `Usage(2)`，`--no-stdin` 可彻底禁用。

### `--path-spec`：结构化路径匹配

spec 以 `/` 分段，默认以当前目录为锚（`--root` 可改），段内只允许两种占位：

| 写法 | 含义 |
|---|---|
| `{name:re:...}` | Rust regex 片段；内层的命名组 `(?<sub>...)` 一并进 captures |
| `{name:glob:*.txt}` | `*` / `?` 段内通配，不跨 `/` |

```powershell
ux --path-spec 'data/{ts:re:\d{4}-\d{2}-\d{2}T\d{2}-\d{2}-\d{2}}_SRRG/render_service/{mins:re:\d+}min/hidumper/txt/{file:glob:*.txt}' --list
```

- 与位置参数互斥；可与 `--root`、`--exclude`、`--fuzzy`、`--sort-by CAPTURE[:num]` 组合。`--sort-by` 按捕获排序（`:num` 为数值比较），用来修正 `10min` 排在 `2min` 前的字典序错序；捕获名必须是 spec 会产出的。
- 目录结尾的 spec 不隐式追加 `**`，必须写出文件段。`glob` 不支持字符类 `[...]`；`re:` 禁止顶层 `|` 与不配平括号。
- 不做日历或时钟合法性校验，有效性由调用方写进 `re:` 片段。最多 64 段、32 个命名捕获；非法 spec 在打开任何目录之前返回 `Usage(2)`。
- captures 是只读字符串元数据，出现在 `--list` 与 `--with-source` 的 `source.captures` 里，按名字字典序输出；要让它进入流水线，用 `captures()` 阶段。

### CSV / TSV 输出

`--output-format csv` / `tsv` 把结果写成一张表，逐行流式输出，可直接交给 pandas 或 Excel 导入。只有对象能成行，一个对象一行；数组、字符串、数字、布尔、`null` 一律报错，提示用 `jq({column: .})` 整形。

| 规则 | 说明 |
|---|---|
| 表头 | `--csv-columns a,b,c` 指定列及顺序；没给则取第一条记录的键，按字典序 |
| 列的范围 | 给了 `--csv-columns`：不在列表里的键丢弃，缺的键留空。没给：后面的记录缺键留空，多出表头以外的键则报错 |
| 单元格 | 字符串原样；数字保留精度；`true` / `false` 原样；`null` 和缺失留空；数组、对象写成紧凑 JSON |
| 转义 | RFC 4180：含分隔符、引号、CR 或 LF 时加引号，内部引号写两遍；UTF-8，无 BOM，行尾 LF |
| 空结果 | 没给 `--csv-columns` 时什么都不输出；给了则只输出表头 |
| 来源列 | `--with-source` 后每行最前面多出 `source_path`、`source_line`、`source_record`（用了 `--path-spec` 再加 `source_captures`），顺序固定；`--csv-columns` 里出现 `source_` 开头的名字是 `Usage(2)` |

- 多出表头以外的键，或数据里有与来源列同名的键时，`ux` 输出一条 `eval` 诊断（`stage` 为 `csv` / `tsv`，带出错记录的 `path` / `line` / `record`）并**立即停止整个运行**，退出码 1，不管有没有 `--strict`。
- 无 BOM 的 UTF-8 在 Excel 里双击打开会把中文读成乱码，请用「数据 → 从文本 / CSV」导入；pandas 不受影响。

## 退出码与诊断

| 退出码 | 含义 |
|---|---|
| `0` | 成功，含零匹配。输出侧管道破裂（如 `\| head` 提前关闭）视为正常终止，不写诊断 |
| `1` | 输入 / 解析 / 求值 / 输出错误；`--max-results` 触顶；`--require-match` 下空结果 |
| `2` | 参数或编译错误，在读取输入前报出 |

- **stdout 只承载数据**，诊断一律走 stderr，每条一行。`--error-format json` 时每行都是可解析的 JSON 对象，panic 也收敛为 `runtime(1)`：

  ```json
  {"code":"eval","exit_code":1,"message":"logs/a.jsonl:2 (record 2): stage `jq`: boom","line":2,"path":"logs/a.jsonl","record":2,"stage":"jq"}
  {"code":"warning","exit_code":0,"message":"no input files matched; add --require-match to make an empty result fail"}
  ```

- `code` 取值：`query` / `usage` / `eval` / `runtime` / `limit_exceeded` / `no_match` / `io` / `warning`。`warning` 不表示失败；`eval` 额外带 `stage` / `path` / `line` / `record`，与输入有关的 `warning` 带 `path`（stdin 为 `null`）。字段只会追加，不会重命名。
- `--quiet`（别名 `--silent`）只压制**不影响结果**的 warning；错误，以及会改变结果集的 warning（`no input files matched`、`binary input skipped`、`incompatible`、`empty file`、`processed N file(s), 0 results`）始终输出，所以加了 `--quiet` 仍能知道文件是否被跳过。
- `--strict` 下首个文件错误就停止；默认继续处理其余文件，`rc=1`，已写出的 jsonl / text 结果保留，`--output-format json` 不输出残缺数组。

`rc=0` 且 stdout 为空不等于抽取失败，按 stderr 判断：

| stderr | 含义 | 建议动作 |
|---|---|---|
| 空 | 没有记录匹配；输入来自管道时也可能是上游什么都没写就退出了 | 复核表达式与 `--input-format`；需要确定性时改用文件输入、shell 的 `pipefail`，或加 `--require-match` |
| `no input files matched` | glob / 目录 / `--path-spec` 没命中 | 用 `ux --list` 复核输入集 |
| `no input files left after --fuzzy/--path-regex filtering` | 发现的文件被后置过滤全部滤掉 | 去掉过滤条件跑 `ux --list`，再检查 `--fuzzy` / `--path-regex` |
| `binary input skipped` / `incompatible` | 文件被跳过 | 按需加 `--force-text` 或调整首阶段 |
| `empty file (no records)` | 文件是空的（空 stdin 不警告） | 与 `--list` 清单对账时记为「空」而非「缺失」 |
| `assumed GB18030` | 编码回退 | 显式 `--encoding` 更稳 |
| `processed N file(s), 0 results` | 文件打开了、没出错，但流水线一条结果都没产出 | 复核表达式 / `--input-format` |

**空结果必须算失败时加 `--require-match`**：没有任何结果就退出 1，stderr 是 `{"code":"no_match","exit_code":1,...}`；输入来自管道时尤其有用。注意两种「没文件」的退出码不同：`--path-spec` 零匹配是 `rc=0` + warning，位置参数指向不存在的路径是 `rc=1` `runtime`。

推荐的调用姿势：

```powershell
ux --list .\logs\                                                                          # 1. 先确认输入集，不读文件内容
ux --quiet --error-format json --input-format jsonl -e 'jq(select(.level == "ERROR"))' .\logs\   # 2. stdout 直接按 JSONL 解析
# 3. 按 stderr 的 code 决定下一步：query / usage 改参数，runtime / io 查数据
```

其他容易误判的点：

- 上游命令提前退出只是关闭管道，`ux` 读到的是 EOF：已读到的完整记录照常处理并退出 0，只有最后一条记录被截断才报错；输入侧的读错误是 `runtime(1)` 并输出诊断。上游是否失败要靠 shell 的 `pipefail` 或文件输入来判断。
- `--output-format json` 叠加 `slurp()` 时数组元素本身也是数组（双层）。`--max-results` 限制的是输出端记录数，`slurp()` 先吃进全部输入，无法被它截断。
- `--input-format text` 的 lines 模式下 `record` 与 `line` 恒相等（空行也算一条）；`--text-mode raw` 把整份输入当作一条记录（`record` 为 1，`line` 为 `null`）；`split()` 切出的片段继承来源记录的 `record` / `line`。
- XPath 表达式里的前缀必须用 `--ns PREFIX=URI` 绑定，URI 与文档的命名空间 URI 匹配，前缀可以和文档不同。
- HTML 由 html5ever 容错解析：会插入隐式 `<tbody>`，元素 / 属性名折叠为小写，`//table/tr`、`//A` 可能静默零匹配。
- `--input-format auto` 会把无扩展名的 JSONL 误判为 JSON，需显式 `--input-format jsonl`；反过来把多行 JSON 文档按 JSONL 读，报错会提示 `--input-format json`。
- 各 shell 对引号、反斜杠、路径的改写规则不同：PowerShell 5.1 会拆坏 `re(r"...")`，cmd.exe 把 `\"` 之后的 `<`、`|` 当成重定向，Git Bash 把 XPath 的 `//a` 改成 UNC 路径导致静默零匹配。含这些字符的参数拿不准就用 `--args-file`，见「Shell 与 `--args-file`」。

## Agent Skill

随仓库提供 `ux-extract` skill（`.agents/skills/ux-extract/`），教 Agent 用 `ux` 做本地抽取：预检、`--list` 先定输入集、九阶段流水线组装、用参数文件执行（推荐写法）、结构化诊断与退出码解读。`.agents/skills/` 是 [Agent Skills 开放规范](https://agentskills.io)约定的跨客户端通用目录，遵循规范的 Agent（Claude Code、Codex、Amp、CodeBuddy 等）会扫描 `~/.agents/skills/`（用户级）与 `<project>/.agents/skills/`（项目级）。

把下面整块复制给 Agent，或者自己照着做。下载工具由执行者自选，Windows、Linux、macOS 用的是同一份：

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
| `--target DIR` | 装进任意识别 `SKILL.md` 的 Agent 原生根目录，如 `python3 ux-extract/scripts/install.py --target ~/.claude/skills` |
| `--force` / `--uninstall` | 覆盖已装副本 / 卸载 |

安装后重启或刷新 Agent，对它说「用 ux 从这个日志目录里抽出所有 ERROR 消息」即可触发。`ux` 不是 skill 的安装前置，但执行抽取任务前需要它。

### 反馈与提问

跑过 `ux_probe.py`、查过 `--help` 与 `references/cli-contract.md`、用 `--list` 确认输入集之后仍无法解释结果时，skill 要求 Agent 用自带脚本提交报告，而不是自己猜或静默换写法：

```powershell
python "$HOME/.agents/skills/ux-extract/scripts/ux_feedback.py" report --kind bug `
  --title "re() named group returns only the first match" `
  --command "ux -e ..." --expected "..." --actual "..." --probe

python "$HOME/.agents/skills/ux-extract/scripts/ux_feedback.py" report --kind question --title "..."
```

- 可复现缺陷 → GitHub Issue（自动带 `agent-report` 标签）；语义 / 边界疑问 → Q&A Discussion。先 `search --query TEXT` 查重，`--dry-run` 预览。
- 无网络或没有 `gh` 时报告落到 `.ux-feedback/outbox/` 并打印提交命令。报告公开可见：只放最小合成样例，不含密钥、客户数据或完整业务日志。
- 维护侧用 `python .github/scripts/feedback_inbox.py` 增量检索新增或有新回复的 Issue / Discussion；通道、分派与关闭标准见 `docs/feedback-loop.md`。

## 开发

```powershell
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --all-targets --locked

python sample/generate.py            # 重建 sample/ 夹具（含非 UTF-8 与二进制文件）
python sample/smoke.py               # 对 release 二进制跑冒烟断言；--only encoding 只跑一组
python sample/export_cases.py        # 重建人工抽样清单 sample/CASES.md，--check 校验不漂移
python perf/bench.py                 # 性能：10 个场景，每个取 5 次中最好的一次
```

- CI 固定 Rust 1.100.1，`rust-toolchain.toml` 钉住同一版本，直接运行即可；本机用别的版本通过不代表 CI 通过，`-D warnings` 会随工具链的新 lint 变化。
- 改了测试数量或 `.agents/skills/` 下的文件时，刷新受控产物，CI 会逐项校验：

  ```powershell
  python .github/scripts/check_test_count.py --write     # 刷新 docs/cli-design.md 里的测试表
  python .github/scripts/check_skill_zip.py --write      # 重建 dist/ux-extract.zip
  ```

- 输出文本或格式有意变化时，`tests/snapshot.rs` 的逐字节快照会失败。确认变化是想要的再重新生成，并像审代码一样审一遍 diff：

  ```powershell
  $env:UX_BLESS='1'; cargo test --test snapshot; Remove-Item Env:\UX_BLESS   # PowerShell
  UX_BLESS=1 cargo test --test snapshot                                        # bash
  ```

- 性能数字只在产生它的那台机器上有意义。判断一次改动是快是慢用 `python perf/bench.py --baseline <旧版本的二进制>`，它在同一台机器上交替测量两个二进制。GitHub Actions 对 master 的每次推送、PR 和 `v*` tag 都做一次同样的对比，当前版本比上一版慢超过 20% 时失败；打 tag 时的测量记录提交回 `perf/results/` 并刷新 `docs/performance.md`。

### 发布

版本由 tag 驱动：`Cargo.toml`、`Cargo.lock`、`CHANGELOG.md`、README 与 `ux --version` 必须是同一个版本号，`.github/scripts/check_release_version.py` 负责校验。推送 `v*` tag（如 `v0.6.0`）后，GitHub Actions 在 Linux x86_64、Windows x86_64、macOS x86_64 / arm64 上构建 `ux-<version>-<target>` 包，连同 `SHA256SUMS` 发布，Release 正文取自 CHANGELOG 中该版本的说明：

```powershell
python .github/scripts/check_release_version.py
git tag v0.6.0
git push origin v0.6.0
```

## 已知限制

- `regex` crate 无回溯引用、无 lookaround。
- CSV 字段一律字符串，数值比较前先 `jq(.n |= tonumber)`。
- XPath 1.0 不承诺完整兼容，只保证实测过的函数与轴。
- `slurp()` 的内存与记录数成正比；与 `--with-source` 同用时只保留第一条来源（会输出 warning）。
- `--skip-incompatible` 只判断首阶段与源文件类型，阶段链中段的类型不匹配仍是错误。
- `--path-spec` 只做段级结构匹配，不做跨段通配，也不提供提取提示（hint）；没有 manpage，用 `--help` 与 `--completions`。
- 库接口不承诺稳定：`pub` 项（`run` / `parse_pipeline` / `cli`）只用于内部分层与测试，稳定契约只有 CLI。

完整契约与设计见 `docs/cli-design.md`、`docs/path-spec-design.md`，变更记录见 `CHANGELOG.md`。
