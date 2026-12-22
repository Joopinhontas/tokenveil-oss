# Connects @CLIENT@ to TokenVeil, the server of your company, and puts everything back on demand.
#
# It changes @NAME@ only, and writes your TokenVeil key next to it, in your own profile. It
# installs nothing, needs no administrator rights, and sends your key to your company's server only.
#
# For a script: TOKENVEIL_KEY holds the key, TOKENVEIL_ACCOUNT is `company` or `personal`.
& {
$ErrorActionPreference = 'Stop'
$client = '@CLIENT@'
$gateway = '@GATEWAY@'
$action = '@ACTION@'

@EDITOR@

# Settings of each kind of account, as "path<TAB>value". Without a value: not used by this account.
$settings = @{
  company = @'
@COMPANY@
'@
  personal = @'
@PERSONAL@
'@
}
# The same for what Codex keeps in tables.
$tables = @{
  company = @'
@COMPANY_TABLES@
'@
  personal = @'
@PERSONAL_TABLES@
'@
}

function Stop-Here([string]$why) { throw "TokenVeil: $why" }
function Read-Text([string]$path) { if (Test-Path -LiteralPath $path) { return [IO.File]::ReadAllText($path) }; return '' }
function Write-Text([string]$path, [string]$text) {
  # In one step, so that an interruption leaves the old file or the new one. Without a byte order mark.
  [IO.File]::WriteAllText("$path.tokenveil-new", $text, (New-Object Text.UTF8Encoding $false))
  Move-Item -Force -LiteralPath "$path.tokenveil-new" -Destination $path
}
function Get-Wanted([string]$list) {
  $wanted = New-Object Collections.Specialized.OrderedDictionary
  foreach ($line in ($list -split "`r?`n")) {
    if ($line) { $path, $value = $line -split "`t", 2; $wanted[$path] = $value }
  }
  return $wanted
}
function Edit-Safely([string]$text, $wanted, [string]$block) {
  try { return Edit-File $text $wanted $block } catch {
    Stop-Here "$file cannot be changed safely ($($_.Exception.Message)), so nothing was changed. Correct it, then try again"
  }
}

if (-not $gateway) { Stop-Here 'your key would travel in clear: open TokenVeil with https:// and copy the command again' }
$profileFolder = if ($env:USERPROFILE) { $env:USERPROFILE } else { $HOME }
$keys = Join-Path $profileFolder '@FOLDER@'
$folder = if ($env:@VARIABLE@) { $env:@VARIABLE@ } else { $keys }
$file = Join-Path $folder '@NAME@'
$keyFile = Join-Path $keys 'tokenveil.key'
$before = Join-Path $folder 'tokenveil-before'
$written = Join-Path $folder 'tokenveil-written'

if ($action -eq 'disconnect') {
  if (-not (Test-Path -LiteralPath $written)) { Stop-Here "$client was not connected with this command" }
  $had = Test-Path -LiteralPath $before
  if ((Read-Text $file) -ceq (Read-Text $written)) {
    if ($had) { Write-Text $file (Read-Text $before) } else { Remove-Item -LiteralPath $file }
  } else {
    # Changed since: only our settings go, and the values they replaced come back.
    $wanted = Get-Wanted $settings.company
    $old = Read-File (Read-Text $before) @($wanted.Keys)
    foreach ($path in @($wanted.Keys)) { $wanted[$path] = "$($old[$path])" }
    Write-Text $file (Edit-Safely (Read-Text $file) $wanted '')
  }
  foreach ($path in $keyFile, $written, $before) { if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path } }
  Write-Host "$client no longer goes through TokenVeil, and your own settings are back."
  return
}

$key = $env:TOKENVEIL_KEY
if (-not $key) {
  $hidden = Read-Host -AsSecureString 'Paste your TokenVeil key (it stays hidden), then press Enter'
  $key = (New-Object Net.NetworkCredential '', $hidden).Password.Trim()
}
if ($key -cnotmatch '\A[A-Za-z0-9_-]+\z') { Stop-Here 'this is not a TokenVeil key: copy it again from your TokenVeil page' }

# Which accounts may this person use? The answer also proves the address and the key.
try { $modes = Invoke-RestMethod -UseBasicParsing -TimeoutSec 20 -Uri "$gateway/modes" -Headers @{ 'X-TokenVeil-Key' = $key } } catch {
  $status = if ($_.Exception.PSObject.Properties['Response'] -and $_.Exception.Response) { [int]$_.Exception.Response.StatusCode } else { 0 }
  if ($status -eq 401 -or $status -eq 403) { Stop-Here 'the server does not accept this key: copy it again from your TokenVeil page' }
  Stop-Here "$gateway does not answer: $($_.Exception.Message)"
}
$allowed = @($modes.@FAMILY@)
$account = $env:TOKENVEIL_ACCOUNT
if (-not $account) {
  $account = if ($allowed -contains 'company' -or -not $allowed) { 'company' } else { 'personal' }
  if ($allowed.Count -gt 1 -and -not $env:TOKENVEIL_KEY) {
    if ((Read-Host 'Who pays? Enter for your company, p for your own account') -like 'p*') { $account = 'personal' }
  }
}
if ('company', 'personal' -cnotcontains $account) { Stop-Here 'TOKENVEIL_ACCOUNT is either company or personal' }
if ($allowed -cnotcontains $account) { Stop-Here "your administrator has not opened $client with the $account account" }

$wanted = Get-Wanted $settings[$account]
$block = $tables[$account]
@PREPARE@
$now = Read-Text $file
$new = Edit-Safely $now $wanted $block
foreach ($path in $folder, $keys) { [void][IO.Directory]::CreateDirectory($path) }
if (-not (Test-Path -LiteralPath $written) -and (Test-Path -LiteralPath $file)) { Write-Text $before $now }
Write-Text $written $new
Write-Text $keyFile $secret
Write-Text $file $new
Write-Host "$client now goes through TokenVeil, with the $account account."
Write-Host "Changed: $file"
if (-not (Get-Command '@PROGRAM@' -ErrorAction SilentlyContinue)) { Write-Host "$client was not found here: this will apply once it is installed." }
}
