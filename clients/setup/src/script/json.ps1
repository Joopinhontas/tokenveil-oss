# Edits settings.json one value at a time: every other byte stays, comments included.
function Edit-Skip([string]$s, [int]$p) {
  while ($p -lt $s.Length) {
    if ([char]::IsWhiteSpace($s[$p])) { $p++ }
    elseif ($s.IndexOf('//', $p, [StringComparison]::Ordinal) -eq $p) { $q = $s.IndexOf("`n", $p); if ($q -lt 0) { return $s.Length }; $p = $q + 1 }
    elseif ($s.IndexOf('/*', $p, [StringComparison]::Ordinal) -eq $p) { $q = $s.IndexOf('*/', $p + 2, [StringComparison]::Ordinal); if ($q -lt 0) { throw 'a comment has no end' }; $p = $q + 2 }
    else { break }
  }
  return $p
}
function Edit-TextEnd([string]$s, [int]$p) {
  for ($p++; $p -lt $s.Length; $p++) {
    if ($s[$p] -eq '\') { $p++ } elseif ($s[$p] -eq '"') { return $p + 1 } elseif ($s[$p] -eq "`n") { break }
  }
  throw 'a text has no end'
}
function Edit-ValueEnd([string]$s, [int]$p) {
  $depth = 0
  do {
    $p = Edit-Skip $s $p
    if ($p -ge $s.Length) { throw 'it is not valid JSON' }
    $c = [string]$s[$p]
    if ($c -eq '"') { $p = Edit-TextEnd $s $p }
    elseif ('{['.Contains($c)) { $depth++; $p++ }
    elseif ('}]'.Contains($c)) { $depth--; $p++ }
    elseif ($depth -gt 0 -and ',:'.Contains($c)) { $p++ }
    else {
      $q = $p
      while ($p -lt $s.Length -and ([string]$s[$p]) -match '[-+.0-9A-Za-z]') { $p++ }
      if ($p -eq $q) { throw 'it is not valid JSON' }
    }
  } while ($depth -gt 0)
  return $p
}
# The members of the object that starts at $p, then where it ends.
function Edit-Members([string]$s, [int]$p) {
  if ($p -ge $s.Length -or $s[$p] -ne '{') { throw '"env", or the whole file, is not an object' }
  $members = New-Object Collections.ArrayList
  $p = Edit-Skip $s ($p + 1)
  while ($p -lt $s.Length -and $s[$p] -ne '}') {
    if ($s[$p] -ne '"') { throw 'it is not valid JSON' }
    $first = $p
    $q = Edit-TextEnd $s $p
    $name = $s.Substring($p + 1, $q - $p - 2)
    if ($name.Contains('\')) { throw 'a setting has an unusual name' }
    $q = Edit-Skip $s $q
    if ($q -ge $s.Length -or $s[$q] -ne ':') { throw 'it is not valid JSON' }
    $from = Edit-Skip $s ($q + 1)
    $to = Edit-ValueEnd $s $from
    [void]$members.Add(@{ Name = $name; First = $first; From = $from; To = $to })
    $p = Edit-Skip $s $to
    if ($p -lt $s.Length -and $s[$p] -eq ',') { $p = Edit-Skip $s ($p + 1) }
    elseif ($p -ge $s.Length -or $s[$p] -ne '}') { throw 'it is not valid JSON' }
  }
  if ($p -ge $s.Length) { throw 'it is not valid JSON' }
  return @{ List = $members; End = $p }
}
function Edit-Set([string]$s, [int]$at, [string]$key, [string]$value, [string]$pad) {
  $object = Edit-Members $s $at
  $known = $false
  for ($i = $object.List.Count - 1; $i -ge 0; $i--) {
    $m = $object.List[$i]
    if ($m.Name -ceq $key) { $s = $s.Substring(0, $m.From) + $value + $s.Substring($m.To); $known = $true }
  }
  if ($known) { return $s }
  $inside = $s.Substring($at + 1, $object.End - $at - 1).TrimEnd()
  $comma = if ($object.List.Count) { ',' } else { '' }
  return $s.Substring(0, $at + 1) + "`n" + $pad + '"' + $key + '": ' + $value + $comma + $inside + "`n" + $pad.Substring(2) + $s.Substring($object.End)
}
function Edit-Remove([string]$s, [int]$at, [string]$key) {
  for (;;) {
    $object = Edit-Members $s $at
    $list = $object.List
    $i = $list.Count - 1
    while ($i -ge 0 -and $list[$i].Name -cne $key) { $i-- }
    if ($i -lt 0) { return $s }
    if ($i -lt $list.Count - 1) {
      # Up to what follows the comma: a comment there is about the next one.
      $s = $s.Substring(0, $list[$i].First) + $s.Substring((Edit-Skip $s $list[$i].To) + 1).TrimStart()
    }
    elseif ($i -gt 0) { $s = $s.Substring(0, $list[$i - 1].To) + $s.Substring($list[$i].To) }
    else { $s = $s.Substring(0, $at + 1) + $s.Substring($object.End) }
  }
}
function Edit-Find([string]$s, [int]$at, [string]$key) {
  foreach ($m in (Edit-Members $s $at).List) { if ($m.Name -ceq $key) { $found = $m } }
  return $found
}
# $wanted: ordered path and value. An empty value removes the setting.
function Edit-File([string]$s, $wanted, [string]$block) {
  if ((Edit-Skip $s 0) -ge $s.Length) { $s = "{}`n" }
  $root = Edit-Skip $s 0
  if ((Edit-Skip $s (Edit-ValueEnd $s $root)) -lt $s.Length) { throw 'it is not valid JSON' }
  # A new setting goes first, so the last one is written first.
  $paths = @($wanted.Keys)
  for ($w = $paths.Count - 1; $w -ge 0; $w--) {
    $path = $paths[$w]; $value = $wanted[$path]; $at = $root; $pad = '  '; $key = $path
    if ($path.StartsWith('env.')) {
      $key = $path.Substring(4); $pad = '    '
      $inner = Edit-Find $s $root 'env'
      if (-not $inner) {
        if ($value -eq '') { continue }
        $s = Edit-Set $s $root 'env' '{}' '  '
        $inner = Edit-Find $s $root 'env'
      }
      $at = $inner.From
    }
    $s = if ($value -eq '') { Edit-Remove $s $at $key } else { Edit-Set $s $at $key $value $pad }
  }
  return $s
}
# The values that $s has for these paths.
function Read-File([string]$s, $paths) {
  $found = @{}
  if ((Edit-Skip $s 0) -ge $s.Length) { return $found }
  $root = Edit-Skip $s 0
  foreach ($path in $paths) {
    $at = $root; $key = $path
    if ($path.StartsWith('env.')) {
      $key = $path.Substring(4)
      $inner = Edit-Find $s $root 'env'
      if (-not $inner) { continue }
      $at = $inner.From
    }
    $m = Edit-Find $s $at $key
    if ($m) { $found[$path] = $s.Substring($m.From, $m.To - $m.From) }
  }
  return $found
}
