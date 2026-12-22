# Edits settings.json one value at a time: every other byte stays, comments included.
#   set WANTED FILE   writes FILE with each "path<TAB>value" of WANTED; no value removes the setting
#   get WANTED FILE   writes "path<TAB>value" for the paths of WANTED, as FILE has them now
function bad(why) { print why > "/dev/stderr"; exit 3 }
function read(name, line, all) {
  while ((getline line < name) > 0) all = all line "\n"
  close(name)
  return all
}
function skip(p, c, q) {
  for (;;) {
    c = substr(s, p, 1)
    if (c == " " || c == "\t" || c == "\n" || c == "\r") p++
    else if (substr(s, p, 2) == "//") { q = index(substr(s, p), "\n"); p += q }
    else if (substr(s, p, 2) == "/*") {
      q = index(substr(s, p + 2), "*/")
      if (!q) bad("a comment has no end")
      p += q + 3
    } else return p
  }
}
function string_end(p, c) {
  for (p++; ; p++) {
    c = substr(s, p, 1)
    if (c == "\\") p++
    else if (c == "\"") return p + 1
    else if (c == "" || c == "\n") bad("a text has no end")
  }
}
function value_end(p, c, depth, q) {
  do {
    p = skip(p)
    c = substr(s, p, 1)
    if (c == "\"") p = string_end(p)
    else if (c == "{" || c == "[") { depth++; p++ }
    else if (c == "}" || c == "]") { depth--; p++ }
    else if ((c == "," || c == ":") && depth) p++
    else {
      for (q = p; substr(s, p, 1) ~ /[-+.0-9A-Za-z]/; p++);
      if (p == q) bad("it is not valid JSON")
    }
  } while (depth > 0)
  return p
}
# Fills name, first, from, to and n for the object that starts at p, and end.
function members(p, q) {
  if (substr(s, p, 1) != "{") bad("`env`, or the whole file, is not an object")
  n = 0
  p = skip(p + 1)
  while (substr(s, p, 1) != "}") {
    if (substr(s, p, 1) != "\"") bad("it is not valid JSON")
    first[++n] = p
    q = string_end(p)
    name[n] = substr(s, p + 1, q - p - 2)
    if (index(name[n], "\\")) bad("a setting has an unusual name")
    q = skip(q)
    if (substr(s, q, 1) != ":") bad("it is not valid JSON")
    from[n] = skip(q + 1)
    to[n] = value_end(from[n])
    p = skip(to[n])
    if (substr(s, p, 1) == ",") p = skip(p + 1)
    else if (substr(s, p, 1) != "}") bad("it is not valid JSON")
  }
  end = p
}
function find(at, key, i) {
  members(at)
  for (i = n; i; i--) if (name[i] == key) return i
  return 0
}
function set(at, key, value, pad, i, known, inside) {
  members(at)
  for (i = n; i; i--) if (name[i] == key) {
    s = substr(s, 1, from[i] - 1) value substr(s, to[i])
    known = 1
  }
  if (known) return
  inside = substr(s, at + 1, end - at - 1)
  sub(/[ \t\r\n]+$/, "", inside)
  s = substr(s, 1, at) "\n" pad "\"" key "\": " value (n ? "," : "") inside "\n" substr(pad, 3) substr(s, end)
}
function remove(at, key, i, next_one) {
  members(at)
  for (i = n; i; i--) if (name[i] == key) {
    if (i < n) {
      # Up to what follows the comma: a comment there is about the next one.
      for (next_one = skip(to[i]) + 1; substr(s, next_one, 1) ~ /[ \t\r\n]/; next_one++);
      s = substr(s, 1, first[i] - 1) substr(s, next_one)
    }
    else if (i > 1) s = substr(s, 1, to[i - 1] - 1) substr(s, to[i])
    else s = substr(s, 1, at) substr(s, end)
    members(at)
  }
}
BEGIN {
  s = read(ARGV[3])
  sub(/^\357\273\277/, "", s)
  root = skip(1)
  if (root > length(s)) { s = "{}\n"; root = 1 }
  if (skip(value_end(root)) <= length(s)) bad("it is not valid JSON")
  while ((getline line < ARGV[2]) > 0) wanted[++count] = line
  # A new setting goes first, so the last one is written first.
  for (w = count; w; w--) {
    tab = index(wanted[w], "\t")
    path = substr(wanted[w], 1, tab - 1)
    value = substr(wanted[w], tab + 1)
    inner = path
    at = root
    if (sub(/^env\./, "", inner)) {
      env = find(root, "env")
      if (!env && ARGV[1] == "set" && value != "") { set(root, "env", "{}", "  "); env = find(root, "env") }
      if (!env) continue
      at = from[env]
    }
    if (ARGV[1] == "get") {
      found = find(at, inner)
      if (found) print path "\t" substr(s, from[found], to[found] - from[found])
    } else if (value == "") remove(at, inner)
    else set(at, inner, value, at == root ? "  " : "    ")
  }
  if (ARGV[1] == "set") printf "%s", s
}
