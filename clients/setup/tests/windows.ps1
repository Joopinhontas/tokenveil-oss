# The scripts for Windows, run as an employee does. `cargo test` covers those for macOS and Linux.
#
#   powershell -File clients/setup/tests/windows.ps1 SCRIPTS     with the real `cmd`, on Windows
#   clients/setup/tests/windows.sh                               on Linux, in a container
#
# SCRIPTS holds what `cargo run --example script` prints, see windows.sh.
param([string]$scripts)
$ErrorActionPreference = 'Stop'
$onWindows = $env:OS -eq 'Windows_NT'
$key = 'employee-key'
$root = Join-Path ([IO.Path]::GetTempPath()) "it's me $PID"
$env:USERPROFILE = $root
$env:CLAUDE_CONFIG_DIR = ''; $env:CODEX_HOME = ''

# The server, in a process of its own.
$server = {
  param($key)
  $listener = New-Object Net.HttpListener
  $listener.Prefixes.Add('http://127.0.0.1:18650/')
  $listener.Start()
  for (;;) {
    $context = $listener.GetContext()
    $good = $context.Request.Headers['X-TokenVeil-Key'] -ceq $key -and $context.Request.RawUrl -eq '/gateway/modes'
    $body = [Text.Encoding]::UTF8.GetBytes('{"anthropic":["company","personal"],"openai":["company","personal"],"refused":{}}')
    $context.Response.StatusCode = if ($good) { 200 } else { 401 }
    $context.Response.ContentType = 'application/json'
    $context.Response.OutputStream.Write($body, 0, $body.Length)
    $context.Response.Close()
  }
}
$job = Start-Job $server -ArgumentList $key
Start-Sleep -Seconds 3

function Check([bool]$ok, [string]$what) { if (-not $ok) { throw "FAILED: $what" }; $script:passed++ }
function Run([string]$name) {
  try { Invoke-Expression ([IO.File]::ReadAllText((Join-Path $scripts "$name.ps1"))) 6>$null; return '' } catch { return "$_" }
}
$before = @{
  'claude-code' = "{`n  // my settings`n  `"model`": `"opus`",`n  `"env`": { `"EDITOR`": `"vim`", `"ANTHROPIC_BASE_URL`": `"https://old`" },`n  `"a`": [`"}`"]`n}`n"
  codex = "# my settings`nmodel_provider = `"other`" # was here`nnotes = `"`"`"`n[analytics]`nenabled = true`n`"`"`"`n`n[model_providers.other]`nname = `"Other`"`n"
}
try {
  foreach ($client in 'claude-code', 'codex') {
    $file = Join-Path $root $(if ($client -eq 'codex') { '.codex/config.toml' } else { '.claude/settings.json' })
    $folder = Split-Path $file
    foreach ($account in 'company', 'personal') {
      foreach ($original in $null, $before[$client]) {
        if (Test-Path -LiteralPath $root) { Remove-Item -Recurse -Force -LiteralPath $root }
        [void](New-Item -ItemType Directory -Force $folder)
        if ($original) { [IO.File]::WriteAllText($file, $original) }
        $env:TOKENVEIL_ACCOUNT = $account

        $env:TOKENVEIL_KEY = 'tkv_other'
        Check ((Run "$client-connect") -like '*does not accept this key*') 'a wrong key is refused'
        Check ((Test-Path -LiteralPath $file) -eq [bool]$original) 'a refusal changes nothing'

        $env:TOKENVEIL_KEY = $key
        Check ((Run "$client-connect") -eq '') 'connected'
        $first = [IO.File]::ReadAllText($file)
        Check ($first.Contains('http://127.0.0.1:18650/gateway/')) 'the address is set'
        Check (-not $original -or $first.Contains('my settings')) 'comments are kept'
        Check ((Run "$client-connect") -eq '' -and [IO.File]::ReadAllText($file) -ceq $first) 'a second time changes nothing'

        if ($onWindows) {
          # The way each client starts it: Claude Code through `cmd`, Codex directly.
          if ($client -eq 'claude-code') {
            $settings = ($first -replace '(?m)^\s*//.*$', '') | ConvertFrom-Json
            $command = if ($account -eq 'company') { $settings.apiKeyHelper } else { $settings.customHeadersHelper }
            $printed = & $env:ComSpec /d /s /c "`"$command`""
          } elseif ($account -eq 'company') {
            $printed = cmd /d /c 'cd /d %USERPROFILE%\.codex&type tokenveil.key'
          } else { $printed = $key }
          Check ("$printed".Contains($key)) 'the command of the client prints the key'
        }

        Check ((Run "$client-disconnect") -eq '') 'disconnected'
        if ($original) { Check ([IO.File]::ReadAllText($file) -ceq $original) 'the first file is back' }
        else { Check (-not (Test-Path -LiteralPath $file)) 'no file is left' }

        if ($original) {
          Check ((Run "$client-connect") -eq '') 'connected again'
          $added = if ($client -eq 'codex') { $first + "`n[mine]`na = 1`n" } else { $first.Replace('opus', 'sonnet') }
          [IO.File]::WriteAllText($file, $added)
          Check ((Run "$client-disconnect") -eq '') 'disconnected after a change'
          $now = [IO.File]::ReadAllText($file)
          Check (-not $now.Contains('gateway') -and $now.Contains('my settings')) 'only our settings go'
          Check ($now.Contains($(if ($client -eq 'codex') { '[mine]' } else { 'sonnet' }))) 'the change is kept'
          Check ($now.Contains($(if ($client -eq 'codex') { 'model_provider = "other"' } else { 'https://old' }))) 'the older value is back'
        }
        Check (-not (Get-ChildItem -Force $folder | Where-Object { $_.Name -like '*tokenveil*' })) 'nothing is left behind'
      }
    }
  }
  Write-Output "ok, $passed checks"
} finally {
  Stop-Job $job
  if (Test-Path -LiteralPath $root) { Remove-Item -Recurse -Force -LiteralPath $root }
}
