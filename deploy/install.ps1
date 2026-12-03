<#
Deplex: one-command install for Windows (Docker Desktop with the WSL 2 backend). Run it again later to update.

  & ([scriptblock]::Create((irm https://github.com/nrahkko/deplex/releases/latest/download/install.ps1))) -Media D:\Media
  powershell -ExecutionPolicy Bypass -File install.ps1 -Media D:\Media   # or download it first and read it

What it does:
  1. checks Docker Desktop and Docker Compose
  2. downloads the release's compose.yaml and checks it against the release's SHA256SUMS
  3. first time: asks for your media folder and writes .env with a random database password
     later runs: keeps .env and moves DEPLEX_VERSION to the new release
  4. starts Deplex, waits for the one-time setup token, copies it to the clipboard and opens the setup page

Never forward Deplex's port to the internet. On a first install the script asks how you will reach Deplex:
  home    at home only (the default)
  vpn     at home, and on your own devices away from home through a VPN (Tailscale, Headscale, NetBird, WireGuard)
  domain  at your own https address behind a reverse proxy: Deplex then listens only on this computer (127.0.0.1)
Guide for each: https://github.com/nrahkko/deplex/blob/main/docs/remote-access.md

Parameters: -Dir (default %USERPROFILE%\deplex), -Media, -Port (8080), -Version vX.Y.Z, -Yes, -NoBrowser,
-NoPull, -Compose <local compose.yaml> (testing, offline), -Access home|vpn|domain, -Bind ADDR (default 0.0.0.0;
127.0.0.1 with -Access domain), -VpnNetwork CIDR (with -Access vpn; default 100.64.0.0/10).
#>
param(
  [string]$Dir = $(if ($env:DEPLEX_DIR) { $env:DEPLEX_DIR } else { Join-Path $HOME 'deplex' }),
  [string]$Media = '',
  [int]$Port = 0,
  [string]$Version = '',
  [switch]$Yes,
  [switch]$NoBrowser,
  [switch]$NoPull,
  [string]$Compose = '',
  [string]$Access = '',
  [string]$Bind = '',
  [string]$VpnNetwork = ''
)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$Repo = if ($env:DEPLEX_REPO) { $env:DEPLEX_REPO } else { 'nrahkko/deplex' }
$Guide = "https://github.com/$Repo/blob/main/docs/remote-access.md"
$Releases = if ($env:DEPLEX_RELEASES_URL) { $env:DEPLEX_RELEASES_URL } else { "https://github.com/$Repo/releases" }

# throw, not exit: run from the web as a scriptblock, exit would close the whole PowerShell window.
function Fail($msg) { Write-Host ''; throw "Error: $msg" }
function Ask($question, $default, $flag) {
  if ($Yes) { return $default }
  $q = if ($default) { "$question [$default]" } else { $question }
  $r = Read-Host $q
  if ([string]::IsNullOrWhiteSpace($r)) { return $default } else { return $r.Trim() }
}
function Sha256($path) { (Get-FileHash -Algorithm SHA256 -LiteralPath $path).Hash.ToLowerInvariant() }
function Fetch($url, $out) {
  if ($url -like 'file://*') { Copy-Item -LiteralPath ([Uri]$url).LocalPath -Destination $out }
  else { Invoke-WebRequest -UseBasicParsing -Uri $url -OutFile $out }
}

function Set-EnvLine($file, $key, $value) {
  $lines = @(Get-Content -LiteralPath $file); $out = @(); $done = $false
  foreach ($l in $lines) { if ($l -like "$key=*") { $out += "$key=$value"; $done = $true } else { $out += $l } }
  if (-not $done) { $out += "$key=$value" }
  [IO.File]::WriteAllLines($file, [string[]]$out)
}
function Get-EnvLine($file, $key) {
  ((Get-Content -LiteralPath $file) | Where-Object { $_ -like "$key=*" } | Select-Object -First 1) -replace "^$key=", ''
}
function Choose-Access {
  Write-Host "Before you start: Deplex holds your family's accounts and decides what children may watch."
  Write-Host 'Never forward its port to the internet. To use Deplex away from home, use a VPN or a reverse proxy'
  Write-Host "with https; the guide for each: $Guide"
  if (-not $script:Access) {
    Write-Host ''
    Write-Host 'How will you use Deplex?'
    Write-Host '  1  At home only: devices on your home network'
    Write-Host '  2  At home, and on your own phones and laptops away from home through a VPN'
    Write-Host '  3  At your own address such as https://media.example.org, behind a reverse proxy'
    $r = Ask 'Choose 1, 2 or 3' '1' '-Access home|vpn|domain'
    switch -Regex ($r) { '^(1|home)$' { $script:Access = 'home' } '^(2|vpn)$' { $script:Access = 'vpn' } '^(3|domain)$' { $script:Access = 'domain' } default { Fail 'choose 1, 2 or 3' } }
  }
  if (-not $script:Bind) { $script:Bind = if ($script:Access -eq 'domain') { '127.0.0.1' } else { '0.0.0.0' } }
  if ($script:Access -eq 'vpn' -and -not $script:VpnNetwork) {
    Write-Host 'Networks that count as home (full quality, home-only links): your VPN, and comma separated your home'
    Write-Host 'network too, e.g. 192.168.1.0/24,100.64.0.0/10. Tailscale, Headscale and NetBird use 100.64.0.0/10.'
    $r = Ask 'Home networks (- to skip)' '100.64.0.0/10' '-VpnNetwork CIDR'
    if ($r -eq '-') { $script:VpnNetwork = '' } elseif ($r -notmatch '^[0-9a-fA-F.:/,]+$') { Fail "not a network: $r" } else { $script:VpnNetwork = $r }
  }
  Write-Host ''
}

if ($Access -and $Access -notin 'home', 'vpn', 'domain') { Fail '-Access is home, vpn or domain' }
if ($Bind -and $Bind -notmatch '^[0-9.]+$') { Fail '-Bind is an IPv4 address such as 127.0.0.1 or 0.0.0.0' }
if ($VpnNetwork -and $VpnNetwork -notmatch '^[0-9a-fA-F.:/,]+$') { Fail '-VpnNetwork is a network such as 100.64.0.0/10' }

Write-Host 'Deplex installer'
Write-Host ''

# 1. Docker
if (-not (Get-Command docker -ErrorAction SilentlyContinue)) {
  Fail 'Docker is not installed. Install Docker Desktop (https://www.docker.com/products/docker-desktop/) with the WSL 2 backend, start it, and run this again.'
}
docker info *> $null
if ($LASTEXITCODE -ne 0) { Fail 'Docker is not running. Start Docker Desktop and run this again.' }
docker compose version *> $null
if ($LASTEXITCODE -ne 0) { Fail "Docker Compose v2 is missing (the 'docker compose' command). Update Docker Desktop." }

# 2. Release and compose.yaml
$Tmp = Join-Path ([IO.Path]::GetTempPath()) ("deplex-" + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $Tmp | Out-Null
try {
  $NewCompose = Join-Path $Tmp 'compose.yaml'
  if ($Compose) {
    if (-not (Test-Path -LiteralPath $Compose)) { Fail "no such file: $Compose" }
    Copy-Item -LiteralPath $Compose -Destination $NewCompose
    if (-not $Version) { $Version = 'latest' }
    Write-Host "Using $Compose (version $Version)"
  } else {
    if (-not $Version) {
      try { $Version = (Invoke-RestMethod -UseBasicParsing "https://api.github.com/repos/$Repo/releases/latest").tag_name }
      catch { Fail 'could not reach GitHub to find the latest release' }
    }
    $base = "$Releases/download/$Version"
    try { Fetch "$base/compose.yaml" $NewCompose } catch { Fail "could not download compose.yaml for $Version" }
    $sums = Join-Path $Tmp 'SHA256SUMS'
    try { Fetch "$base/SHA256SUMS" $sums } catch { Fail "could not download SHA256SUMS for $Version" }
    $want = (Get-Content -LiteralPath $sums | Where-Object { $_ -match '^\s*([0-9a-fA-F]{64})\s+\*?compose\.yaml\s*$' } | Select-Object -First 1)
    if (-not $want) { Fail "compose.yaml is not listed in the release's SHA256SUMS" }
    $want = ($want.Trim() -split '\s+')[0].ToLowerInvariant()
    if ((Sha256 $NewCompose) -ne $want) { Fail 'compose.yaml does not match SHA256SUMS: the download is damaged or altered' }
    Write-Host "Release $Version, compose.yaml checked against SHA256SUMS"
  }
  $Tag = $Version -replace '^v', ''

  # 3. Settings
  New-Item -ItemType Directory -Force -Path $Dir | Out-Null
  $Dir = (Resolve-Path -LiteralPath $Dir).Path
  $EnvFile = Join-Path $Dir '.env'
  if (Test-Path -LiteralPath $EnvFile) {
    $lines = @(Get-Content -LiteralPath $EnvFile)
    $old = ($lines | Where-Object { $_ -like 'DEPLEX_VERSION=*' } | Select-Object -First 1) -replace '^DEPLEX_VERSION=', ''
    if ($old -eq $Tag) {
      Write-Host "Deplex $Tag is already installed in ${Dir}: making sure it runs"
    } else {
      Write-Host "Updating $Dir from $(if ($old) { $old } else { '?' }) to $Tag"
      $r = Ask 'Continue' 'yes' '-Yes'
      if ($r -notmatch '^(y|yes|k|kyllä)$') { Fail 'cancelled, nothing changed' }
    }
    $out = @(); $done = $false
    foreach ($l in $lines) { if ($l -like 'DEPLEX_VERSION=*') { $out += "DEPLEX_VERSION=$Tag"; $done = $true } else { $out += $l } }
    if (-not $done) { $out += "DEPLEX_VERSION=$Tag" }
    [IO.File]::WriteAllLines($EnvFile, [string[]]$out)
    if ($Access -or $Bind) {
      if (-not $Access) { $Access = Get-EnvLine $EnvFile 'DEPLEX_ACCESS' }
      if (-not $Access) { $Access = 'home' }
      if (-not $Bind) { $Bind = if ($Access -eq 'domain') { '127.0.0.1' } else { '0.0.0.0' } }
      Set-EnvLine $EnvFile 'DEPLEX_ACCESS' $Access
      Set-EnvLine $EnvFile 'DEPLEX_BIND' $Bind
      if ($VpnNetwork) { Set-EnvLine $EnvFile 'DEPLEX_HOME_NETWORKS' $VpnNetwork }
      Write-Host "Access level: $Access (listening on $Bind)"
    }
    $Access = Get-EnvLine $EnvFile 'DEPLEX_ACCESS'; $Bind = Get-EnvLine $EnvFile 'DEPLEX_BIND'
    $p = Get-EnvLine $EnvFile 'DEPLEX_PORT'
    $Port = if ($p) { [int]$p } else { 8080 }
  } else {
    foreach ($c in 'deplex', 'deplex-db', 'deplex-jellyfin') {
      $wd = (docker inspect -f '{{index .Config.Labels "com.docker.compose.project.working_dir"}}' $c 2>$null)
      if ($LASTEXITCODE -eq 0 -and $wd -and ($wd.Trim() -ne $Dir)) {
        Fail "a Deplex container ($c) from $($wd.Trim()) already runs here. Use that folder (-Dir), or stop it first: docker compose --project-directory `"$($wd.Trim())`" down"
      }
    }
    Choose-Access
    if (-not $Media) { $Media = Ask 'Your media folder (with subfolders such as movies, shows, music)' '' '-Media PATH' }
    if (-not $Media) { Fail 'no media folder given' }
    if (-not (Test-Path -LiteralPath $Media -PathType Container)) { Fail "the media folder does not exist: $Media" }
    $Media = (Resolve-Path -LiteralPath $Media).Path -replace '\\', '/'
    if ($Port -eq 0) { $Port = 8080 }
    if (Get-Command Get-NetTCPConnection -ErrorAction SilentlyContinue) {
      if (Get-NetTCPConnection -State Listen -LocalPort $Port -ErrorAction SilentlyContinue) { Fail "port $Port is in use; choose another with -Port" }
    }
    $bytes = New-Object byte[] 24
    [Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($bytes)
    $pw = -join ($bytes | ForEach-Object { $_.ToString('x2') })
    $tz = 'UTC'
    try {
      $iana = $null
      if ([TimeZoneInfo]::TryConvertWindowsIdToIanaId([TimeZoneInfo]::Local.Id, [ref]$iana)) { $tz = $iana }
      elseif ([TimeZoneInfo]::Local.Id -match '/') { $tz = [TimeZoneInfo]::Local.Id }
    } catch { if ([TimeZoneInfo]::Local.Id -match '/') { $tz = [TimeZoneInfo]::Local.Id } }
    # compose.yaml limits Jellyfin to 4 CPUs; Docker refuses a limit above what it has (Docker Desktop may get 2).
    $ncpu = 0; [int]::TryParse(((docker info --format '{{.NCPU}}' 2>$null) | Out-String).Trim(), [ref]$ncpu) | Out-Null
    $envLines = @(
      '# Deplex settings (written by install.ps1). Every variable: docs/configuration.md',
      "DEPLEX_VERSION=$Tag", "DEPLEX_MEDIA_PATH=$Media", "DEPLEX_PORT=$Port",
      "# How Deplex is reached (home, vpn, domain) and the address it listens on. Guide: $Guide",
      "DEPLEX_ACCESS=$Access", "DEPLEX_BIND=$Bind", "POSTGRES_PASSWORD=$pw", "TZ=$tz"
    )
    if ($VpnNetwork) { $envLines += "DEPLEX_HOME_NETWORKS=$VpnNetwork" }
    if ($ncpu -gt 0 -and $ncpu -lt 4) { $envLines += "DEPLEX_JELLYFIN_CPUS=$ncpu.0" }
    if ($env:DEPLEX_IMAGE_BASE) { $envLines += "DEPLEX_IMAGE_BASE=$($env:DEPLEX_IMAGE_BASE)" }
    [IO.File]::WriteAllLines($EnvFile, [string[]]$envLines)
    Write-Host "Settings written to $EnvFile"
  }
  $target = Join-Path $Dir 'compose.yaml'
  if ((Test-Path -LiteralPath $target) -and ((Sha256 $target) -ne (Sha256 $NewCompose))) {
    Copy-Item -LiteralPath $target -Destination (Join-Path $Dir 'compose.yaml.previous') -Force
  }
  Copy-Item -LiteralPath $NewCompose -Destination $target -Force
} finally {
  Remove-Item -Recurse -Force -LiteralPath $Tmp -ErrorAction SilentlyContinue
}

# 4. Start
Push-Location $Dir
try {
  if (-not $NoPull) {
    Write-Host 'Downloading images (about 1 GB the first time)...'
    docker compose pull
    if ($LASTEXITCODE -ne 0) { Fail 'downloading the images failed' }
  }
  docker compose up -d
  if ($LASTEXITCODE -ne 0) { Fail 'starting Deplex failed' }
} finally { Pop-Location }

Write-Host ''
Write-Host 'Waiting for Deplex to start (up to 3 minutes)...'
$Url = "http://localhost:$Port"
$token = ''; $needs = $null
for ($i = 0; $i -lt 90; $i++) {
  try { $st = Invoke-RestMethod -UseBasicParsing -TimeoutSec 5 "$Url/api/setup/status"; $needs = [bool]$st.needsSetup } catch { $needs = $null }
  if ($needs -eq $true) {
    $m = (docker logs deplex 2>&1 | Out-String) | Select-String -Pattern 'Setup token: ([A-Za-z0-9_-]+)' -AllMatches
    if ($m -and $m.Matches.Count -gt 0) { $token = $m.Matches[$m.Matches.Count - 1].Groups[1].Value; break }
  } elseif ($needs -eq $false) { break }
  Start-Sleep -Seconds 2
}

Write-Host ''
if ($token) {
  $copied = $false
  try { Set-Clipboard -Value $token; $copied = $true } catch {}
  Write-Host "Deplex $Tag is running. Finish the setup in your browser:"
  Write-Host ''
  Write-Host "  $Url/setup"
  Write-Host ''
  Write-Host "Setup token (asked on the first screen): $token"
  if ($copied) { Write-Host 'The token is on your clipboard.' }
  if (-not $NoBrowser) { try { Start-Process "$Url/setup" } catch {} }
} elseif ($needs -eq $false) {
  Write-Host "Deplex $Tag is running at $Url (setup was already done)."
  if (-not $NoBrowser) { try { Start-Process $Url } catch {} }
} else {
  Write-Host 'Deplex did not answer yet. State and the latest log lines:'
  Push-Location $Dir; docker compose ps; Pop-Location
  docker logs --tail 30 deplex 2>&1
  Fail 'Deplex did not start'
}
Write-Host ''
switch ($Access) {
  'domain' {
    Write-Host "Deplex listens only on this computer (${Bind}:$Port). Point your reverse proxy at http://127.0.0.1:$Port"
    Write-Host "and read the guide (https, CrowdSec, port forwarding, sign-in): $Guide#level-3-your-own-domain"
  }
  'vpn' {
    Write-Host "At home: http://<this computer's IP>:$Port    On your VPN: http://<this computer's VPN address>:$Port"
    Write-Host "(allow Docker through the firewall)    VPN guide: $Guide#level-2-vpn"
  }
  default {
    Write-Host "Other devices at home: http://<this computer's IP>:$Port (allow Docker through the firewall)"
    Write-Host "Never forward port $Port to the internet. Away from home: $Guide"
  }
}
Write-Host "Folder: $Dir    Update later: run this script again.    Stop: cd `"$Dir`"; docker compose stop"
