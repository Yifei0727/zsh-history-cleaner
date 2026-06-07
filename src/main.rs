use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;

/// Zsh history entry in extended format
#[derive(Debug, Clone)]
#[allow(dead_code)]
struct HistoryEntry {
    timestamp: i64,
    duration: i64, // kept for completeness
    command: String,
    raw: String,
}

/// Detect if bytes are valid UTF-8 and free of control/noise characters
fn is_valid_text(bytes: &[u8]) -> bool {
    if bytes.is_empty() {
        return false;
    }

    // Check for null bytes (binary corruption)
    if bytes.contains(&0x00) {
        return false;
    }

    // Try to decode as UTF-8
    match std::str::from_utf8(bytes) {
        Ok(s) => {
            // Reject lines containing only whitespace
            if s.trim().is_empty() {
                return false;
            }
            // Reject lines with too many unprintable characters (more than 10% noise)
            let printable_count = s
                .chars()
                .filter(|c| c.is_ascii_graphic() || c.is_ascii_whitespace())
                .count();
            let total_chars = s.chars().count();
            if total_chars > 0 && (printable_count as f64 / total_chars as f64) < 0.8 {
                return false;
            }
            true
        }
        Err(_) => false,
    }
}

/// Parse a single zsh extended history line: ": <timestamp>:<duration>;<command>"
fn parse_history_line(line: &str) -> Option<HistoryEntry> {
    let line = line.trim_end_matches('\n').trim_end_matches('\r');

    if line.is_empty() {
        return None;
    }

    // Must start with ": "
    if !line.starts_with(": ") {
        return None;
    }

    let rest = &line[2..];

    // Find the first ':' after timestamp
    let colon_pos = rest.find(':')?;
    let timestamp_str = &rest[..colon_pos];
    let timestamp: i64 = timestamp_str.trim().parse().ok()?;

    let after_colon = &rest[colon_pos + 1..];

    // Find the ';' that separates duration from command
    let semicolon_pos = after_colon.find(';')?;
    let duration_str = &after_colon[..semicolon_pos];
    let duration: i64 = duration_str.trim().parse().ok()?;

    let command = after_colon[semicolon_pos + 1..].to_string();

    if command.trim().is_empty() {
        return None;
    }

    // Validate command text is clean
    if !is_valid_text(command.as_bytes()) {
        return None;
    }

    Some(HistoryEntry {
        timestamp,
        duration,
        command,
        raw: line.to_string(),
    })
}

/// Detect if a raw byte line is valid zsh history (either extended format or malformed)
fn is_valid_history_line(bytes: &[u8]) -> bool {
    if bytes.is_empty() {
        return false;
    }

    // Remove trailing newline/cr
    let trimmed = if bytes.ends_with(b"\n") {
        &bytes[..bytes.len() - 1]
    } else {
        bytes
    };
    let trimmed = if trimmed.ends_with(b"\r") {
        &trimmed[..trimmed.len() - 1]
    } else {
        trimmed
    };

    if trimmed.is_empty() {
        return false;
    }

    // Must be valid UTF-8
    let s = match std::str::from_utf8(trimmed) {
        Ok(s) => s,
        Err(_) => return false,
    };

    // Must start with ": " (extended history format)
    if !s.starts_with(": ") {
        return false;
    }

    // Must contain ":" and ";" in the right places
    let rest = &s[2..];
    if let Some(colon_pos) = rest.find(':') {
        // Timestamp part must be numeric
        let ts_part = &rest[..colon_pos];
        if ts_part.trim().parse::<i64>().is_err() {
            return false;
        }
        let after_colon = &rest[colon_pos + 1..];
        if let Some(semi_pos) = after_colon.find(';') {
            let dur_part = &after_colon[..semi_pos];
            if dur_part.trim().parse::<i64>().is_err() {
                return false;
            }
            let cmd = &after_colon[semi_pos + 1..];
            // Command must not be empty and must be valid text
            if cmd.trim().is_empty() || !is_valid_text(cmd.as_bytes()) {
                return false;
            }
            true
        } else {
            false
        }
    } else {
        false
    }
}

/// Read history entries from a file
fn read_history_file(path: &Path) -> Vec<HistoryEntry> {
    let mut entries = Vec::new();

    let data = match fs::read(path) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("  [SKIP] Cannot read {}: {}", path.display(), e);
            return entries;
        }
    };

    let _total_size = data.len();
    let mut removed_bytes: usize = 0;
    let mut corrupted_lines = 0;
    let mut valid_lines = 0;

    // Process line by line, handling non-UTF-8 regions
    let mut start = 0;
    for i in 0..data.len() {
        if data[i] == b'\n' {
            let line_bytes = &data[start..i];
            if is_valid_history_line(line_bytes) {
                if let Ok(s) = std::str::from_utf8(line_bytes) {
                    if let Some(entry) = parse_history_line(s) {
                        entries.push(entry);
                        valid_lines += 1;
                    } else {
                        corrupted_lines += 1;
                        removed_bytes += line_bytes.len() + 1; // +1 for newline
                    }
                }
            } else {
                corrupted_lines += 1;
                removed_bytes += line_bytes.len() + 1;
            }
            start = i + 1;
        }
    }

    // Handle last line without trailing newline
    if start < data.len() {
        let line_bytes = &data[start..];
        if is_valid_history_line(line_bytes) {
            if let Ok(s) = std::str::from_utf8(line_bytes) {
                if let Some(entry) = parse_history_line(s) {
                    entries.push(entry);
                    valid_lines += 1;
                } else {
                    corrupted_lines += 1;
                    removed_bytes += line_bytes.len();
                }
            }
        } else {
            corrupted_lines += 1;
            removed_bytes += line_bytes.len();
        }
    }

    println!(
        "    Lines: {} valid, {} corrupted/invalid (removed {} bytes)",
        valid_lines, corrupted_lines, removed_bytes
    );

    entries
}

/// Normalize command string: collapse multiple whitespace into single space, trim
fn normalize_command(cmd: &str) -> String {
    let mut result = String::with_capacity(cmd.len());
    let mut prev_was_space = false;

    for c in cmd.chars() {
        if c.is_whitespace() {
            if !prev_was_space {
                result.push(' ');
                prev_was_space = true;
            }
        } else {
            result.push(c);
            prev_was_space = false;
        }
    }

    result.trim().to_string()
}

/// Deduplicate entries by normalized command (ignoring whitespace differences,
/// ignoring timestamp), keeping the last occurrence.
fn deduplicate(entries: Vec<HistoryEntry>) -> Vec<HistoryEntry> {
    use std::collections::HashSet;

    let mut seen = HashSet::new();
    let mut result = Vec::new();

    // Iterate in reverse to keep the LAST occurrence
    for entry in entries.into_iter().rev() {
        let key = normalize_command(&entry.command);
        if seen.insert(key) {
            result.push(entry);
        }
    }

    result.reverse();
    result
}

/// Find all zsh history files in a directory
fn find_history_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();

    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return files,
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if name.contains("zsh_history") || name.contains(".history") || name.contains("history")
            {
                files.push(path);
            }
        }
    }

    // Sort by modification time (newest first)
    files.sort_by(|a, b| {
        let m_a = fs::metadata(a).and_then(|m| m.modified()).ok();
        let m_b = fs::metadata(b).and_then(|m| m.modified()).ok();
        m_a.cmp(&m_b).reverse()
    });

    files
}

fn print_usage() {
    eprintln!("Usage: fix_zsh_history <command> [options]");
    eprintln!();
    eprintln!("Commands:");
    eprintln!(
        "  check   <history_file>        - Check for invalid lines, binary data, and duplicates"
    );
    eprintln!(
        "  clean   <history_file>         - Clean in-place: remove invalid lines + deduplicate"
    );
    eprintln!("                                   (auto-creates .bak backup)");
    eprintln!("  merge   <dir> [output_file]    - Merge all history files: deduplicate, sort by");
    eprintln!("                                   timestamp, write cleaned result");
    eprintln!("                                   (default output: <dir>/.zsh_history_merged)");
    eprintln!("  fix     <history_file>         - Alias for clean");
    eprintln!();
    eprintln!("Examples:");
    eprintln!("  fix_zsh_history check ~/.zsh_history");
    eprintln!("  fix_zsh_history clean ~/.zsh_history");
    eprintln!("  fix_zsh_history merge ~/.zsh_history.d/ merged_history");
    eprintln!("  fix_zsh_history merge ~/");
}

fn cmd_check(path: &Path) {
    println!("Checking: {}", path.display());
    let data = match fs::read(path) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("Error: Cannot read {}: {}", path.display(), e);
            process::exit(1);
        }
    };

    let mut total_lines = 0;
    let mut invalid_lines = 0;
    let mut duplicate_lines = 0;
    let mut consecutive_dup_lines = 0;
    let mut invalid_bytes: Vec<(usize, String)> = Vec::new();

    // Parse valid entries for duplicate detection
    let mut entries: Vec<HistoryEntry> = Vec::new();

    let mut start = 0;
    for i in 0..data.len() {
        if data[i] == b'\n' {
            total_lines += 1;
            let line_bytes = &data[start..i];
            if is_valid_history_line(line_bytes) {
                if let Ok(s) = std::str::from_utf8(line_bytes) {
                    if let Some(entry) = parse_history_line(s) {
                        entries.push(entry);
                    } else {
                        invalid_lines += 1;
                    }
                }
            } else {
                invalid_lines += 1;
                let preview = match std::str::from_utf8(line_bytes) {
                    Ok(s) => {
                        if s.len() > 80 {
                            format!("{}...", &s[..80])
                        } else {
                            s.to_string()
                        }
                    }
                    Err(_) => format!("[BINARY DATA: {} bytes]", line_bytes.len()),
                };
                invalid_bytes.push((start, preview));
            }
            start = i + 1;
        }
    }

    // Check last line
    if start < data.len() {
        total_lines += 1;
        let line_bytes = &data[start..];
        if is_valid_history_line(line_bytes) {
            if let Ok(s) = std::str::from_utf8(line_bytes) {
                if let Some(entry) = parse_history_line(s) {
                    entries.push(entry);
                } else {
                    invalid_lines += 1;
                }
            }
        } else {
            invalid_lines += 1;
            let preview = match std::str::from_utf8(line_bytes) {
                Ok(s) => {
                    if s.len() > 80 {
                        format!("{}...", &s[..80])
                    } else {
                        s.to_string()
                    }
                }
                Err(_) => format!("[BINARY DATA: {} bytes]", line_bytes.len()),
            };
            invalid_bytes.push((start, preview));
        }
    }

    println!("  Total lines: {}", total_lines);
    println!("  Invalid/corrupted lines: {}", invalid_lines);
    println!("  Valid lines: {}", entries.len());

    if !invalid_bytes.is_empty() {
        println!();
        println!("Invalid lines (offset: preview):");
        for (offset, preview) in &invalid_bytes {
            println!("  @{}: {}", offset, preview);
        }
    }

    // Detect duplicates
    if entries.len() > 1 {
        use std::collections::HashSet;
        let mut seen = HashSet::new();
        let mut dup_indices: Vec<(usize, String)> = Vec::new();

        // Consecutive duplicate commands (normalized whitespace)
        for i in 1..entries.len() {
            if normalize_command(&entries[i].command) == normalize_command(&entries[i - 1].command)
            {
                consecutive_dup_lines += 1;
            }
        }

        // Duplicate commands (same normalized command regardless of timestamp)
        for (idx, entry) in entries.iter().enumerate() {
            let key = normalize_command(&entry.command);
            if !seen.insert(key) {
                duplicate_lines += 1;
                let preview = if entry.raw.len() > 80 {
                    format!("{}...", &entry.raw[..80])
                } else {
                    entry.raw.clone()
                };
                dup_indices.push((idx, preview));
            }
        }

        if duplicate_lines > 0 {
            println!();
            println!(
                "Duplicate commands (same normalized command, any timestamp): {}",
                duplicate_lines
            );
            for (idx, preview) in &dup_indices {
                println!("  #{}: {}", idx, preview);
            }
        }

        if consecutive_dup_lines > duplicate_lines {
            println!();
            println!(
                "Consecutive duplicate commands (same command repeated): {}",
                consecutive_dup_lines - duplicate_lines
            );
        }

        if duplicate_lines == 0 && consecutive_dup_lines == 0 {
            println!("  Duplicates: none");
        }
    } else {
        println!("  Duplicates: none");
    }
}

fn cmd_clean(path: &Path) {
    println!("Cleaning: {}", path.display());

    let data = match fs::read(path) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("Error: Cannot read {}: {}", path.display(), e);
            process::exit(1);
        }
    };

    // Create/overwrite backup with current file content before modifying
    let bak_path = path.with_extension("zsh_history.bak");
    if let Err(e) = fs::write(&bak_path, &data) {
        eprintln!(
            "Warning: Cannot create backup {}: {}",
            bak_path.display(),
            e
        );
    } else {
        println!("  Backup created: {}", bak_path.display());
    }

    // Step 1: Parse all valid entries
    let mut entries: Vec<HistoryEntry> = Vec::new();
    let mut invalid_count = 0;

    let mut start = 0;
    for i in 0..data.len() {
        if data[i] == b'\n' {
            let line_bytes = &data[start..i];
            if is_valid_history_line(line_bytes) {
                if let Ok(s) = std::str::from_utf8(line_bytes) {
                    if let Some(entry) = parse_history_line(s) {
                        entries.push(entry);
                    } else {
                        invalid_count += 1;
                    }
                }
            } else {
                invalid_count += 1;
            }
            start = i + 1;
        }
    }

    // Handle last line
    if start < data.len() {
        let line_bytes = &data[start..];
        if is_valid_history_line(line_bytes) {
            if let Ok(s) = std::str::from_utf8(line_bytes) {
                if let Some(entry) = parse_history_line(s) {
                    entries.push(entry);
                } else {
                    invalid_count += 1;
                }
            }
        } else {
            invalid_count += 1;
        }
    }

    println!(
        "  Parsed {} valid entries, {} invalid/corrupted",
        entries.len(),
        invalid_count
    );

    // Step 2: Remove duplicates
    let before_dedup = entries.len();
    let entries = deduplicate(entries);
    let after_dedup = entries.len();
    println!("  Removed {} duplicate entries", before_dedup - after_dedup);

    // Step 3: Write clean output
    let mut out = String::new();
    for entry in &entries {
        out.push_str(&entry.raw);
        out.push('\n');
    }

    if let Err(e) = fs::write(path, &out) {
        eprintln!("Error: Cannot write {}: {}", path.display(), e);
        process::exit(1);
    }

    println!("  Original size: {} bytes", data.len());
    println!("  New size: {} bytes", out.len());
    println!(
        "  Removed total: {} lines ({} invalid + {} duplicates)",
        invalid_count + (before_dedup - after_dedup),
        invalid_count,
        before_dedup - after_dedup
    );
}

fn cmd_merge(dir: &Path, output: &Path) {
    println!("Scanning for history files in: {}", dir.display());

    let files = find_history_files(dir);

    if files.is_empty() {
        eprintln!("Error: No history files found in {}", dir.display());
        println!();
        println!(
            "  Tip: Run 'find {} -name \"*history*\"' to see available files",
            dir.display()
        );
        process::exit(1);
    }

    println!("  Found {} history file(s):", files.len());
    for f in &files {
        let size = fs::metadata(f).map(|m| m.len()).unwrap_or(0);
        println!("    {} ({} bytes)", f.display(), size);
    }
    println!();

    let mut all_entries: Vec<HistoryEntry> = Vec::new();

    for f in &files {
        println!("Processing: {}", f.display());
        let entries = read_history_file(f);
        println!("    Parsed {} valid entries", entries.len());
        all_entries.extend(entries);
    }

    println!();
    println!("Total entries before dedup: {}", all_entries.len());

    // Deduplicate
    let deduped = deduplicate(all_entries);
    println!("Total entries after dedup: {}", deduped.len());

    // Sort by timestamp
    let mut sorted = deduped;
    sorted.sort_by_key(|e| e.timestamp);

    println!();
    println!(
        "Timestamp range: {} ~ {}",
        sorted.first().map(|e| e.timestamp).unwrap_or(0),
        sorted.last().map(|e| e.timestamp).unwrap_or(0)
    );

    // Write output
    let mut out = String::new();
    for entry in &sorted {
        out.push_str(&entry.raw);
        out.push('\n');
    }

    if let Err(e) = fs::write(output, &out) {
        eprintln!("Error: Cannot write {}: {}", output.display(), e);
        process::exit(1);
    }

    println!();
    println!("Merged history written to: {}", output.display());
    println!("  Size: {} bytes", out.len());
}

fn main() {
    let args: Vec<String> = env::args().collect();

    if args.len() < 3 {
        print_usage();
        process::exit(1);
    }

    let command = &args[1];

    match command.as_str() {
        "check" => {
            let path = Path::new(&args[2]);
            cmd_check(path);
        }
        "clean" | "fix" => {
            let path = Path::new(&args[2]);
            cmd_clean(path);
        }
        "merge" => {
            let dir = Path::new(&args[2]);
            let output = if args.len() >= 4 {
                PathBuf::from(&args[3])
            } else {
                dir.join(".zsh_history_merged")
            };
            cmd_merge(dir, &output);
        }
        _ => {
            eprintln!("Unknown command: {}", command);
            print_usage();
            process::exit(1);
        }
    }
}
