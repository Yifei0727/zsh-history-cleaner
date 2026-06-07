# fix_zsh_history

Zsh 历史记录文件修复工具 — 检查、清理无效行、去重、合并备份文件。

## 功能概览

| 命令 | 说明 |
|------|------|
| `check` | 检查文件中的无效行、二进制损坏、重复指令 |
| `clean` / `fix` | 清理无效行 + 去重，原地修改（自动备份） |
| `merge` | 合并目录下所有 history 文件，去重并按时间排序 |

## 安装

### 方式一：Cargo 编译

```bash
git clone <your-repo-url>
cd fix_zsh_history
cargo build --release

# 编译产物位于
target/release/fix_zsh_history
```

### 方式二：直接运行

```bash
cargo run -- <command> [options]
```

## 用户使用手册

### `check` — 检查历史文件

扫描文件中的问题行并报告统计信息，**不会修改文件**。

```bash
fix_zsh_history check ~/.zsh_history
```

输出示例：

```
Checking: /Users/neo/.zsh_history
  Total lines: 15234
  Invalid/corrupted lines: 3
  Valid lines: 15231

Invalid lines (offset: preview):
  @372: [BINARY DATA: 26 bytes]
  @15678: some corrupted text without proper format
  @15902: another invalid line

Duplicate commands (same normalized command, any timestamp): 128
  #45: : 1700000000:0;ls
  #203: : 1700000005:0;  ls  -la
  ...

Consecutive duplicate commands (same command repeated): 23
```

#### 检测规则

| 问题类型 | 检测方式 |
|----------|----------|
| 二进制损坏 | 包含 `\x00` 空字节或无效 UTF-8 序列 |
| 格式错误 | 不符合 `: <timestamp>:<duration>;<command>` 格式 |
| 非打印字符 | 超过 10% 的字符不可打印 |
| 空行/空白行 | 仅含空白字符的行 |
| 重复指令 | 归一化后命令相同（忽略空白差异、忽略时间戳） |
| 连续重复 | 相邻两行归一化后命令相同 |

### `clean` / `fix` — 清理并去重

删除无效行 + 去重，原地修改文件。**执行前会强制备份当前文件内容**。

```bash
# 清理 ~/.zsh_history（自动创建备份）
fix_zsh_history clean ~/.zsh_history

# fix 是 clean 的别名
fix_zsh_history fix ~/.zsh_history
```

输出示例：

```
Cleaning: /Users/neo/.zsh_history
  Backup created: /Users/neo/.zsh_history.zsh_history.bak
  Parsed 15231 valid entries, 3 invalid/corrupted
  Removed 128 duplicate entries
  Original size: 524288 bytes
  New size: 487650 bytes
  Removed total: 131 lines (3 invalid + 128 duplicates)
```

#### 清理规则

1. **删除无效行** — 二进制损坏、格式错误、空行等
2. **去重** — 按归一化后的命令内容去重（忽略空白差异），保留最后一条出现
3. **自动备份** — 每次执行 `clean` 都会**强制覆盖**备份文件，确保备份始终反映修改前的状态

#### 去重示例

```
# 原始文件（7 条记录）
: 1700000000:0;ls target
: 1700000001:0;  ls    target      ← 归一化后 = "ls target"，与 #1 重复
: 1700000002:0;    ls  target      ← 重复
: 1700000003:0;ls target           ← 重复（保留此条，最后出现）
: 1700000004:0;echo   hello  world ← 归一化后 = "echo hello world"
: 1700000005:0;echo hello world    ← 重复（保留此条，最后出现）
: 1700000006:0;cat  file.txt       ← 唯一

# 清理后（3 条记录）
: 1700000003:0;ls target
: 1700000005:0;echo hello world
: 1700000006:0;cat  file.txt
```

### `merge` — 合并历史文件

扫描指定目录下所有包含 `history` 的历史文件，合并、去重、按时间戳排序，输出到一个文件。

```bash
# 合并 ~/ 下所有历史文件，输出到默认路径 ~/.zsh_history_merged
fix_zsh_history merge ~/

# 指定输出文件
fix_zsh_history merge ~/.zsh_history.d/ merged_history
```

输出示例：

```
Scanning for history files in: /Users/neo/.zsh_history.d/
  Found 5 history file(s):
    /Users/neo/.zsh_history.d/.zsh_history (482 KB)
    /Users/neo/.zsh_history.d/.zsh_history.bak (490 KB)
    /Users/neo/.zsh_history.d/other_history (12 KB)

Processing: /Users/neo/.zsh_history.d/.zsh_history
    Lines: 15231 valid, 3 corrupted/invalid (removed 128 bytes)
    Parsed 15231 valid entries
Processing: /Users/neo/.zsh_history.d/.zsh_history.bak
    Lines: 15200 valid, 0 corrupted/invalid (removed 0 bytes)
    Parsed 15200 valid entries

Total entries before dedup: 30431
Total entries after dedup: 15832

Timestamp range: 1690000000 ~ 1710000000

Merged history written to: /Users/neo/.zsh_history.d/merged_history
  Size: 496 KB
```

#### merge 做了什么

| 步骤 | 说明 |
|------|------|
| 1. 扫描 | 查找目录下文件名包含 `history` / `zsh_history` 的文件 |
| 2. 解析 | 逐行解析每个文件，过滤无效行 |
| 3. 合并 | 将所有有效条目合并到一个集合 |
| 4. 去重 | 按归一化命令去重（忽略空白），保留最后出现的一条 |
| 5. 排序 | 按时间戳从小到大排序 |
| 6. 输出 | 写入目标文件 |

文件扫描按**修改时间**从新到旧排序，确保合并时优先使用最新文件的数据。

## 开发说明

### 项目结构

```
fix_zsh_history/
├── Cargo.toml        # 项目配置（纯 Rust，无外部依赖）
├── src/
│   └── main.rs       # 全部逻辑（~660 行）
└── README.md
```

### 技术栈

- **语言**: Rust
- **依赖**: 标准库（`std::fs`, `std::path`, `std::collections::HashSet`），零外部依赖
- **Rust 版本**: edition 2024

### 核心模块

| 函数 | 说明 |
|------|------|
| `is_valid_text()` | 检测字节是否为有效文本（UTF-8、非空、无二进制噪声） |
| `parse_history_line()` | 解析单行历史记录 `: <ts>:<dur>;<cmd>` |
| `is_valid_history_line()` | 验证整行是否为合法历史格式 |
| `read_history_file()` | 读取整个文件，逐行解析为 `HistoryEntry` |
| `normalize_command()` | 将命令中的连续空白折叠为单个空格并 trim |
| `deduplicate()` | 按归一化命令去重（忽略时间戳），保留最后出现 |
| `find_history_files()` | 扫描目录下所有 history 文件，按修改时间排序 |
| `cmd_check()` | 检查命令实现 |
| `cmd_clean()` | 清理命令实现（无效行过滤 + 去重 + 备份） |
| `cmd_merge()` | 合并命令实现（扫描 + 解析 + 去重 + 排序 + 写入） |

### 数据结构

```rust
struct HistoryEntry {
    timestamp: i64,    // Unix 时间戳
    duration: i64,     // 命令执行时长（秒）
    command: String,   // 执行的命令原文
    raw: String,       // 原始行文本（保留原样输出）
}
```

### 构建与测试

```bash
# 调试构建
cargo build

# 发布构建
cargo build --release

# 直接运行
cargo run -- check ~/.zsh_history
cargo run -- clean ~/.zsh_history
cargo run -- merge ~/ out.txt

# 检查编译警告
cargo clippy
```

### 设计要点

1. **零依赖** — 全部使用 Rust 标准库，无需安装任何第三方包
2. **行级处理** — 按 `\n` 分割字节流，支持逐行处理非 UTF-8 数据（二进制损坏行不会污染整个文件）
3. **强制备份** — `clean` 每次执行前都覆盖 `.bak` 备份，确保可回滚
4. **空白归一化** — 去重时通过 `normalize_command()` 将 `ls   -la` 和 `ls -la` 视为相同命令
5. **保留最后出现** — 去重策略优先保留文件中最后出现的条目（即最近执行的那次）

### 与 zsh 兼容性

本工具针对 zsh **extended history** 格式设计，格式为：

```
: <unix_timestamp>:<duration_seconds>;<command>
```

这是 zsh 默认的历史格式（通过 `setopt EXTENDED_HISTORY` 启用）。若你的 zsh 配置使用非 extended 格式（纯命令列表），本工具将无法解析，因为所有行都不符合 `: ...` 格式，会被全部标记为无效。

## 常见问题

### Q: clean 后还需要做什么？

清理后的文件可以直接被 zsh 加载。建议：

```bash
# 让 zsh 重新加载历史
fc -R ~/.zsh_history
```

或者新开一个终端窗口即可。

### Q: 备份文件有什么用？

如果清理结果不满意，可以手动恢复：

```bash
cp ~/.zsh_history.zsh_history.bak ~/.zsh_history
```

### Q: merge 是否会改变源文件？

**不会。** `merge` 只读取不写入，所有源文件保持不变。结果写入指定的输出文件（默认 `.zsh_history_merged`）。

### Q: 如何处理文件名不包含 "history" 的历史文件？

`merge` 命令按文件名匹配（包含 `history` / `zsh_history` 字样）。若不匹配，重命名文件或直接使用 `clean` 单独处理。

### Q: 为什么按命令去重而不是按时间戳+命令？

因为同一命令（如 `ls`）在不同时间执行是正常行为，但 zsh 某些异常场景（如 shell 崩溃、多终端竞争写入）会产生大量相同命令的重复记录。按命令去重并保留最后一条，能有效清理这些异常数据，同时保留每个命令的最新执行记录。

## License

MIT
