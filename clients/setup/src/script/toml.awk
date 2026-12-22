# Edits config.toml line by line: what it does not own stays as it is, comments included.
#   set WANTED FILE BLOCK   writes FILE with each "path<TAB>value" of WANTED, no value removes the
#                           setting, and with BLOCK in place of any [model_providers.tokenveil]
#   get WANTED FILE         writes "path<TAB>value" for the paths of WANTED, as FILE has them now
function bad(why) { print why > "/dev/stderr"; exit 3 }
# Follows texts and lists over the lines, to know where a setting really starts.
function scan(line, p, c, three) {
  for (p = 1; p <= length(line); p++) {
    c = substr(line, p, 1)
    three = substr(line, p, 3)
    if (text == "") {
      if (c == "#") return
      if (three == "\"\"\"" || three == "\047\047\047") { text = three; p += 2 }
      else if (c == "\"" || c == "\047") text = c
      else if (c == "[" || c == "{") depth++
      else if (c == "]" || c == "}") depth--
    } else if (c == "\\" && substr(text, 1, 1) == "\"") p++
    else if (length(text) == 1 ? c == text : three == text) {
      p += length(text) - 1
      # A long text may end with one or two quotes of its own.
      if (length(text) == 3) while (substr(line, p + 1, 1) == substr(text, 1, 1)) p++
      text = ""
    }
  }
  if (length(text) == 1) bad("a text has no end")
}
function plain(name) { gsub(/[ \t\r"\047]/, "", name); return name }
function inside(path, table) { return path == table || index(path, table ".") == 1 }
function parent(path) { sub(/\.[^.]*$/, "", path); return path }
# An [analytics] that only held our setting goes with it.
function emptied(i) { return (isTitle[i] == "analytics" || isTitle[i] == "feedback") && !used[isTitle[i]] }
BEGIN {
  ours = "model_providers.tokenveil"
  while ((getline line < ARGV[2]) > 0) {
    tab = index(line, "\t")
    paths[++count] = substr(line, 1, tab - 1)
    wanted[paths[count]] = substr(line, tab + 1)
  }
  while ((getline line < ARGV[3]) > 0) {
    # A setting or a title only starts outside every text and list.
    if (text == "" && !depth) {
      drop = 0
      trimmed = line
      sub(/^[ \t]+/, "", trimmed)
      if (trimmed ~ /^\[/) {
        table = trimmed
        sub(/^\[+/, "", table)
        sub(/\].*$/, "", table)
        table = plain(table)
        drop = inside(table, ours)
        if (!drop && trimmed !~ /^\[\[/) { title[table] = kept + 1; isTitle[kept + 1] = table }
      } else if (trimmed ~ /^(#|\r?$)/) drop = inside(table, ours) && trimmed !~ /^#/
      else {
        equal = index(line, "=")
        if (!equal) bad("it is not valid TOML")
        path = (table == "" ? "" : table ".") plain(substr(line, 1, equal - 1))
        drop = inside(path, ours)
        if (path in wanted) {
          drop = 1
          value = substr(line, equal + 1)
          if (match(value, /"[^"]*"|\047[^\047]*\047|true|false/)) now[path] = substr(value, RSTART, RLENGTH)
        } else if (path == "model_providers" || path == "analytics" || path == "feedback")
          bad("`" path "` is written on one line: turn it into a [" path "] table")
        if (!drop && table != "") used[table] = 1
        if (!drop && table == "") dotted[parent(path)] = 1
      }
    }
    scan(line)
    if (!drop) keep[++kept] = line
  }
  if (text != "" || depth) bad("it is not valid TOML")
  if (ARGV[1] == "get") {
    for (i = 1; i <= count; i++) if (paths[i] in now) print paths[i] "\t" now[paths[i]]
    exit
  }
  for (i = 1; i <= count; i++) {
    path = paths[i]
    value = wanted[path]
    table = parent(path)
    if (value == "") continue
    if (table == path || dotted[table]) print path " = " value
    else if (used[table]) after[title[table]] = after[title[table]] substr(path, length(table) + 2) " = " value "\n"
    else last = last "\n[" table "]\n" substr(path, length(table) + 2) " = " value "\n"
  }
  while (kept && (keep[kept] ~ /^[ \t\r]*$/ || emptied(kept))) kept--
  for (i = 1; i <= kept; i++) {
    if (emptied(i)) {
      if (keep[i + 1] ~ /^[ \t\r]*$/) i++
      continue
    }
    print keep[i]
    printf "%s", after[i]
  }
  if (ARGV[4] != "") while ((getline line < ARGV[4]) > 0) block = block line "\n"
  if (block != "") printf "\n%s", block
  printf "%s", last
}
