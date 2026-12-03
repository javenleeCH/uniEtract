# 性能记录

> 本文件由 `python perf/bench.py --table` 从 `perf/results/` 下的记录生成，**请勿手工编辑**。
> 每个场景取 5 次运行中最好的一次，单位是输入吞吐量 MB/s（1 MB = 10<sup>6</sup> 字节）；目录发现场景的输入很小，按每秒发现的文件数计。
> 数字只在产生它的机器上有意义，所以每一列都标明了来源，不同来源的列之间不能直接比较。`github-ubuntu-latest` 由 GitHub Actions 在打 tag 时自动记录，每个版本一条；`local` 是在开发机上手动记录的。
> **不要用下表的数字比较两个版本的快慢。** 共享的 CI 机器每次分到的硬件不同，同一个二进制在两次运行里的绝对数字可能相差两成以上。请看下一节「相对上一版本的变化」，那是把两个二进制放在同一个任务里交替运行测得的；或者在本机运行 `python perf/bench.py --baseline <旧版本的二进制>`，它用的是同样的方法。

## 各版本吞吐量

| 场景 | 说明 | 0.5.0（github-ubuntu-latest） | 0.5.0（local） | 0.6.0（github-ubuntu-latest） | 0.6.0（local） |
|---|---|---:|---:|---:|---:|
| `jsonl/identity` | 30 万条 8 键记录解析后原样输出：JSON 进出的基线 | 48.96 MB/s | 25.29 MB/s | 69.03 MB/s | 23.90 MB/s |
| `jsonl/two-stages` | 同样的记录经过两次阶段转换 | 30.35 MB/s | 15.99 MB/s | 44.36 MB/s | 15.22 MB/s |
| `jsonl/project` | 每条记录重组为 4 个键的新对象 | 22.99 MB/s | 9.83 MB/s | 32.05 MB/s | 9.62 MB/s |
| `jsonl/filter` | 只保留 10% 的记录 | 44.72 MB/s | 18.44 MB/s | 63.47 MB/s | 18.38 MB/s |
| `jsonl/csv-output` | 同样的记录输出为 CSV | 45.65 MB/s | 22.06 MB/s | 66.09 MB/s | 20.68 MB/s |
| `jsonl/with-source` | 每条结果附带来源对象 | 44.26 MB/s | 22.37 MB/s | 62.42 MB/s | 21.80 MB/s |
| `jsonl/slurp` | 全部记录聚合成一个数组再计数，内存随记录数增长 | 39.64 MB/s | 29.66 MB/s | 46.65 MB/s | 27.82 MB/s |
| `text/regex` | 50 万行文本逐行做正则命名捕获，命中 10% | 155.28 MB/s | 66.55 MB/s | 199.86 MB/s | 66.20 MB/s |
| `csv/to-json` | 20 万行 CSV 解析为对象 | 27.72 MB/s | 12.98 MB/s | 40.06 MB/s | 13.05 MB/s |
| `discover/list` | 在 40 个子目录里发现 2000 个文件，只列清单不读内容 | 126,588 文件/秒 | 11,272 文件/秒 | 141,760 文件/秒 | 11,498 文件/秒 |

## 相对上一版本的变化

正值表示比上一版本快。只在两个版本使用同一套参数名时才能这样比较；没有这一列的记录，是因为它的上一版本还不认识这些参数。

| 场景 | 0.6.0 对 0.5.0（github-ubuntu-latest） |
|---|---:|
| `jsonl/identity` | -0.2% |
| `jsonl/two-stages` | +0.7% |
| `jsonl/project` | +2.2% |
| `jsonl/filter` | -1.2% |
| `jsonl/csv-output` | +1.5% |
| `jsonl/with-source` | +0.5% |
| `jsonl/slurp` | -0.0% |
| `text/regex` | -3.1% |
| `csv/to-json` | +4.7% |
| `discover/list` | -0.1% |

## 记录时的环境

| 版本 | 来源 | 记录时间 | 提交 | 系统 | CPU | 核数 |
|---|---|---|---|---|---|---:|
| 0.5.0 | github-ubuntu-latest | 2026-12-03 | `c6b0e7a` | Linux 7.0.0-1020-azure | AMD EPYC 9V74 80-Core Processor | 4 |
| 0.5.0 | local | 2026-12-03 | `dec8f05` | Windows 11 | Intel(R) Core(TM) i7-10700 CPU @ 2.90GHz | 16 |
| 0.6.0 | github-ubuntu-latest | 2026-12-03 | `4631d0d` | Linux 7.0.0-1020-azure | AMD EPYC 9V45 96-Core Processor | 4 |
| 0.6.0 | local | 2026-12-03 | `6d80f8c` | Windows 11 | Intel(R) Core(TM) i7-10700 CPU @ 2.90GHz | 16 |

