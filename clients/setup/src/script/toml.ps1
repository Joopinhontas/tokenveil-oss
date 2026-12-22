# Edits config.toml line by line: what it does not own stays as it is, comments included.
function Edit-Parse([string]$s, $wanted) {
  $ours = 'model_providers.tokenveil'
  $plain = { param($name) $name -replace '[\s"'']', '' }
  $inside = { param($path, $table) $path -ceq $table -or $path.StartsWith("$table.", [StringComparison]::Ordinal) }
  $r = @{ Keep = New-Object Collections.ArrayList; Titles = @{}; Used = @{}; Dotted = @{}; Now = @{} }
  $text = ''; $depth = 0; $table = ''; $drop = $false
  $lines = $s -split "`r?`n"
  if ($lines.Count -and $lines[-1] -eq '') { $lines = @($lines | Select-Object -SkipLast 1) }
  foreach ($line in $lines) {
    # A setting or a title only starts outside every text and list.
    if ($text -eq '' -and $depth -eq 0) {
      $drop = $false
      $trimmed = $line.TrimStart()
      if ($trimmed.StartsWith('[')) {
        $table = & $plain ($trimmed -replace '^\[+', '' -replace '\].*$', '')
        $drop = & $inside $table $ours
        if (-not $drop -and -not $trimmed.StartsWith('[[')) { $r.Titles[$table] = $r.Keep.Count }
      } elseif ($trimmed -eq '') { $drop = & $inside $table $ours }
      elseif (-not $trimmed.StartsWith('#')) {
        $equal = $line.IndexOf('=')
        if ($equal -lt 0) { throw 'it is not valid TOML' }
        $path = & $plain $line.Substring(0, $equal)
        if ($table) { $path = "$table.$path" }
        $drop = & $inside $path $ours
        if (@($wanted) -ccontains $path) {
          $drop = $true
          if ($line.Substring($equal + 1) -match '"[^"]*"|''[^'']*''|true|false') { $r.Now[$path] = $Matches[0] }
        } elseif ('model_providers', 'analytics', 'feedback' -ccontains $path) {
          throw "'$path' is written on one line: turn it into a [$path] table"
        }
        if (-not $drop) {
          if ($table) { $r.Used[$table] = $true } else { $r.Dotted[($path -replace '\.[^.]*$', '')] = $true }
        }
      }
    }
    # Follow texts and lists over the lines.
    for ($p = 0; $p -lt $line.Length; $p++) {
      $c = [string]$line[$p]
      $three = if ($p + 3 -le $line.Length) { $line.Substring($p, 3) } else { '' }
      if ($text -eq '') {
        if ($c -eq '#') { break }
        if ($three -eq '"""' -or $three -eq "'''") { $text = $three; $p += 2 }
        elseif ($c -eq '"' -or $c -eq "'") { $text = $c }
        elseif ('[{'.Contains($c)) { $depth++ }
        elseif (']}'.Contains($c)) { $depth-- }
      } elseif ($c -eq '\' -and $text[0] -eq '"') { $p++ }
      elseif ($(if ($text.Length -eq 1) { $c } else { $three }) -eq $text) {
        $p += $text.Length - 1
        # A long text may end with one or two quotes of its own.
        if ($text.Length -eq 3) { while ($p + 1 -lt $line.Length -and $line[$p + 1] -eq $text[0]) { $p++ } }
        $text = ''
      }
    }
    if ($text.Length -eq 1) { throw 'a text has no end' }
    if (-not $drop) { [void]$r.Keep.Add($line) }
  }
  if ($text -ne '' -or $depth -ne 0) { throw 'it is not valid TOML' }
  return $r
}
# $wanted: ordered path and value. An empty value removes the setting.
function Edit-File([string]$s, $wanted, [string]$block) {
  $r = Edit-Parse $s @($wanted.Keys)
  $top = @(); $last = @(); $after = @{}
  foreach ($path in $wanted.Keys) {
    $value = $wanted[$path]
    if ($value -eq '') { continue }
    $table = $path -replace '\.[^.]*$', ''
    $name = $path.Substring($path.LastIndexOf('.') + 1)
    if ($table -ceq $path -or $r.Dotted[$table]) { $top += "$path = $value" }
    elseif ($r.Used[$table]) { $after[$r.Titles[$table]] = @($after[$r.Titles[$table]]) + "$name = $value" }
    else { $last += '', "[$table]", "$name = $value" }
  }
  # An [analytics] that only held our setting goes with it.
  $emptied = @('analytics', 'feedback' | Where-Object { $r.Titles.ContainsKey($_) -and -not $r.Used[$_] } | ForEach-Object { $r.Titles[$_] })
  $kept = @()
  for ($i = 0; $i -lt $r.Keep.Count; $i++) {
    if ($emptied -contains $i) {
      if ($i + 1 -lt $r.Keep.Count -and "$($r.Keep[$i + 1])".Trim() -eq '') { $i++ }
      continue
    }
    $kept += $r.Keep[$i]
    if ($after.ContainsKey($i)) { $kept += @($after[$i] | Where-Object { $_ }) }
  }
  $count = $kept.Count
  while ($count -gt 0 -and $kept[$count - 1].Trim() -eq '') { $count-- }
  $all = $top + @($kept | Select-Object -First $count)
  if ($block) { $all += '', $block.TrimEnd() }
  $all += $last
  if (-not $all.Count) { return '' }
  return ($all -join "`n") + "`n"
}
# The values that $s has for these paths.
function Read-File([string]$s, $paths) { return (Edit-Parse $s $paths).Now }
