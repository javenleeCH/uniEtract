# ux 抽取配方

## 推荐写法：参数文件

Agent 执行时把命令写成参数文件再交给 `ux`，不经过任何 shell 的引号规则，bash、pwsh、PowerShell 5.1、cmd.exe 下结果一致：

```text
# job.args：一行一个参数，# 开头的行是注释
--error-format
json
--input-format
jsonl
--output-format
text
-e
jq(select(.level == "ERROR") | .id)
app.jsonl
```

```powershell
ux --args-file job.args
```

下面的配方为了易读都写成一行。执行时机械转换即可：每个参数各占一行，`-e` 整体是一个参数、原样照抄，不加任何转义。文件里和命令行上不要重复同一个选项；`ux --args-file job.args extra.log` 可以追加输入。

## 约定

- 一行形式的 `-e` 是**一个参数**，手敲时 PowerShell 7+ 与 bash 用单引号包住。含 `"`、`\`、`//`，或 shell 是 PowerShell 5.1 / cmd.exe / Git Bash 时，一律改用上面的参数文件。
- 示例中的文件名按实际输入替换。先跑 `ux --list` 确认输入集。
- Agent / CI 场景统一加 `--error-format json`；无人值守再加 `--no-stdin`（此时必须给出文件路径）。
- Windows Git Bash / MSYS2 执行含 `//` 的 XPath：用 `--args-file`，或先设 `MSYS2_ARG_CONV_EXCL='*'`，或直接用 PowerShell。

## JSON / JSONL

```powershell
# 取字段
ux --error-format json --output-format text -e 'jq(.id)' data.json

# 嵌套数组展开 + 重整形
ux --error-format json -e 'jq(.items[].msg) | re(r"user=(?<id>\d+)") | jq({id})' data.json

# JSONL 过滤（显式 --input-format，避免 auto 误判）
ux --error-format json --input-format jsonl -e 'jq(select(.level == "ERROR"))' app.jsonl

# 多文档 YAML / TOML
ux --input-format yaml -e 'jq(.name)' config.yaml
ux --input-format toml -e 'jq(.database.host)' config.toml
```

## 文本 / 日志 / 正则

```powershell
# 逐行正则命名捕获
Get-Content app.log -Encoding utf8 | ux --input-format text --output-format text -e 're(r"ERROR: (?<message>.*)") | jq(.message)'

# 长驻管道：逐条 flush，避免误判无输出
tail -f app.log | ux --line-buffered --input-format text --output-format text -e 're(r"ERROR: (?<m>.*)") | jq(.m)'

# raw 文本按分隔符切分再匹配
ux --input-format text --text-mode raw -e 'split(r"\r?\n----------------\r?\n") | re(r"(?<id>\d{6})")' report.txt
```

## CSV / TSV

```powershell
# CSV 字段一律字符串；数值比较前先转换（把 id 换成实际列名）
ux --input-format csv -e 'jq(.id |= tonumber) | jq(select(.id > 1))' rows.csv
ux --input-format tsv --output-format text -e 'jq(.name)' rows.tsv
```

## XML / HTML

```powershell
# 命名空间的 URI 参与匹配，表达式前缀可与文档前缀不同
ux --ns b=urn:books --input-format xml --output-format text -e 'xpath("//b:book") | attr("sku")' books.xml

# HTML 链接 → 属性 → 正则 → 取值
ux -e 'xpath("//a") | attr("href") | re(r"^https://(?<host>[^/]+)") | jq(.host)' page.html
```

HTML 容错树会插入隐式 `<tbody>` 并把标签/属性名折叠为小写；`//table/tr`、`//A` 可能静默零匹配，按实际 DOM 写表达式。

## 目录 / 多文件

```powershell
# 先预演
ux --list .\logs\ --exclude '*.tmp'

# 递归 + 模糊过滤 + 跳过不兼容文件
ux --fuzzy prodconfig --skip-incompatible -e 'jq(.database.host)' .

# 限制结果数：触顶是错误而非截断
ux --max-results 100 -e 'jq(.id)' big.jsonl
```

## 聚合：先 map，再 slurp()，最后 reduce

`slurp()` 之后的 jq 作用在「整个数组」这一个值上。它是唯一的跨记录 reduce，内存与记录数成正比。

```powershell
# 总条数（输出 3）
ux --input-format jsonl --output-format text -e 'slurp() | jq(length)' sample/basic/events.jsonl

# 分组计数（输出 [{"count":1,"level":"ERROR"},{"count":2,"level":"INFO"}]）
ux --input-format jsonl -e 'slurp() | jq(group_by(.level) | map({level: .[0].level, count: length}))' sample/basic/events.jsonl

# 分组求和（输出 ERROR=2 INFO=4）
ux --input-format jsonl --output-format text -e 'slurp() | jq(group_by(.level) | map(.[0].level + "=" + (map(.n) | add | tostring)) | join(" "))' sample/basic/events.jsonl

# 先逐条过滤取值（map），再求和（reduce）：输出 4
'{"n":1}', '{"n":3}' | ux --input-format jsonl --output-format text -e 'jq(.n) | slurp() | jq(add)'
```

- `slurp()` 把每条输入记录原样装进数组，不拆也不拍平。记录本身是数组时得到的是「数组的数组」，要一维结果就接 `jq(add)`。
- `--max-results` 限制的是输出记录数，不能用来截断进入 `slurp()` 的记录数。
- 记录数很大时不要 `slurp()`：用 `--output-format jsonl` 流式输出，把 reduce 交给外部工具。

## 表格输出（CSV / TSV）

```powershell
# 一个对象一行；列顺序就是 --csv-columns 的顺序（输出 id,name / 1,alice / 2,bob / 3,carol）
ux --output-format csv --csv-columns id,name -e 'jq(.users[])' sample/basic/users.json

# 不指定列：表头取首条记录的键，按字典序（输出 level,n / INFO,1 / ERROR,2 / INFO,3）
ux --output-format csv -e 'jq({level, n})' sample/basic/events.jsonl

# 制表符分隔（输出 id<TAB>name / 1<TAB>alice / …）
ux --output-format tsv -e 'jq(.users[] | {id, name})' sample/basic/users.json

# 没有结果时，指定了列就只剩表头（输出 n,level）
ux --output-format csv --csv-columns n,level -e 'jq(select(.n > 99))' sample/basic/events.jsonl
```

- 只有对象能成行；标量先整形，例如 `jq({value: .})`。
- 不指定列时，记录里出现表头以外的键会让整个运行立即停止（`eval`，`stage: csv`）。键不统一时用 `--csv-columns` 明确列出要的列，列表以外的键按设计丢弃。
- 输出无 BOM，Excel 请用「从文本/CSV」导入。需要来源时加 `--with-source`，见「溯源」。

## 溯源

```powershell
# --with-source 不能与 --output-format text 组合
ux --input-format jsonl --with-source -e 'jq(.id)' events.jsonl

# 表格里的来源：每行最前面加 source_path、source_line、source_record 三列
# （输出 source_path,source_line,source_record,n / sample/basic/events.jsonl,1,1,1 / …）
ux --output-format csv --with-source -e 'jq({n})' sample/basic/events.jsonl
```

JSON 输出为 `{value, source:{path,line,record}}`；CSV/TSV 把来源摊成固定的几列，放在数据列前面。用 `--path-spec` 时两者都会再带上 `captures`（表格里是 `source_captures` 列，默认只读字符串，需 `captures()` 阶段注入才能进流水线）。

## 结构化路径筛选

```powershell
ux --path-spec 'data/{ts:re:\d{4}-\d{2}-\d{2}T\d{2}-\d{2}-\d{2}}_SRRG/render_service/{mins:re:\d+}min/hidumper/txt/{file:glob:*.txt}' --list
```

完整语法与陷阱见 `references/path-spec.md`。

## 编码与非 UTF-8

```powershell
ux --encoding gb18030 --input-format text --output-format text -e 're(r"ERROR: (?<m>.*)") | jq(.m)' legacy.log
ux --encoding utf-16le --input-format text -e 'jq(.)' utf16.txt
```

不指定时 `auto` 回退会在 stderr 输出 `assumed GB18030` warning；要求确定性时显式传 `--encoding`。

## stdin 与无人值守

```powershell
# 显式 - 声明 stdin，避免终端挂起
ux --input-format jsonl --output-format text -e 'jq(.id)' -

# 无人值守：完全拒绝 stdin，必须给路径。--quiet 只压非结果影响告警，
# 跳文件/空文件/零匹配等结果影响告警仍会输出（JSON 带 category:result_set）。
ux --no-stdin --error-format json --quiet -e 'jq(.id)' .\data\

# 结构化错误驱动的调用骨架
ux --list .\data\
ux --quiet --error-format json --input-format jsonl -e 'jq(select(.level == "ERROR"))' .\data\
```

按 `code` 分支重试：`usage` / `query` 改参数或语法，`runtime` / `io` / `eval` 查数据，`limit_exceeded` 提高上限或收窄输入。

## 组合建议

| 目标 | 组合 |
|---|---|
| 先确认再执行 | `ux --list` → `ux --error-format json ...` |
| 大输入 | `--output-format jsonl` + 显式 `--input-format` + `--line-buffered`（若为管道） |
| 需要来源 | `--with-source` + `--output-format jsonl` / `--output-format json` |
| 要一张表 | `--output-format csv` / `tsv` + `--csv-columns` 固定列 |
| 路径带语义 | `--path-spec` + `--list` 预演 |
| 完整性优先 | 文件输入，不用管道；`--quiet` 现在只压非结果影响告警，结果影响告警（跳文件/空文件/零匹配）仍可见 |
| 不允许部分结果 | 加 `--strict` |
