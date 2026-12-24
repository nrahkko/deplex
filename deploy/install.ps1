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

Parameters: -Dir (default %USERPROFILE%\deplex), -Media, -MediaExtra PATH[,PATH…] (other folders or disks for media,
seen as /media2 … /media4; up to three), -Port (8080), -Version vX.Y.Z, -Yes, -NoBrowser,
-NoPull, -Check (only check that this computer is ready; changes nothing), -NoBackup (update without the database backup saved in backups\ before the version changes),
-Compose <local compose.yaml> (testing, offline), -Access home|vpn|domain, -Bind ADDR (default 0.0.0.0;
127.0.0.1 with -Access domain), -HomeNetwork CIDR (also -VpnNetwork; networks that count as home, with -Access vpn
or domain; with vpn the default is 100.64.0.0/10),
-Proxy edge|traefik|other (with -Access domain: install the bundled Traefik + CrowdSec, use your own Traefik, or
another reverse proxy), -ProxyHost gateway|ADDR (with -Proxy other: gateway = the proxy runs on this computer and
Deplex listens only on 127.0.0.1; an IPv4 address = the proxy runs on that computer), -Domain NAME, -Email ADDR (Let's Encrypt renewal warnings, with -Proxy edge),
-EdgeBehind ADDR (with -Proxy edge: another proxy at this IPv4 address already has port 443 and passes your name on without
decrypting it, with the PROXY protocol; the certificate then comes through 443 only; none turns this off again),
-TraefikNetwork, -TraefikResolver, -TraefikEntrypoint (with -Proxy traefik; defaults traefik, letsencrypt, websecure),
-Radio on|off (Radiopaja: song recorder, live radio and podcasts, each chosen separately; asked on a first install),
-RadioRecording, -RadioLive, -RadioPodcasts on|off (with Radiopaja: the song recorder, default off; live radio and podcasts, default on),
-AI on|off (AI search by meaning, a local model on this computer; never added by itself: asked only on a first install,
default no; off removes the model server and the model again),
-AddOverlay NAME[,NAME…], -RemoveOverlay NAME[,NAME…] (turn an optional part on or off later: nvidia, intel, livetv,
livetv-fi, livetv-teksti, adbreaks, arr, sonarr). Overlays already in COMPOSE_FILE are kept on updates and refreshed.
#>
param(
  [string]$Dir = $(if ($env:DEPLEX_DIR) { $env:DEPLEX_DIR } else { Join-Path $HOME 'deplex' }),
  [string]$Media = '',
  [string[]]$MediaExtra = @(),
  [int]$Port = 0,
  [string]$Version = '',
  [switch]$Yes,
  [switch]$NoBrowser,
  [switch]$NoPull,
  [switch]$NoBackup,
  [switch]$Check,
  [string]$Compose = '',
  [string]$Access = '',
  [string]$Bind = '',
  [Alias('HomeNetwork')][string]$VpnNetwork = '',
  [string]$Proxy = '',
  [string]$ProxyHost = '',
  [string]$Domain = '',
  [string]$Email = '',
  [string]$EdgeBehind = '',
  [string]$TraefikNetwork = '',
  [string]$TraefikResolver = '',
  [string]$TraefikEntrypoint = '',
  [string]$Radio = '',
  [string]$RadioRecording = '',
  [string]$RadioLive = '',
  [string]$RadioPodcasts = '',
  [string]$AI = '',
  [string[]]$AddOverlay = @(),
  [string[]]$RemoveOverlay = @()
)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$Repo = if ($env:DEPLEX_REPO) { $env:DEPLEX_REPO } else { 'nrahkko/deplex' }
$Guide = "https://github.com/$Repo/blob/main/docs/remote-access.md"
$Releases = if ($env:DEPLEX_RELEASES_URL) { $env:DEPLEX_RELEASES_URL } else { "https://github.com/$Repo/releases" }

# throw, not exit: run from the web as a scriptblock, exit would close the whole PowerShell window.
function Fail($msg) { Write-Host ''; throw "Error: $msg" }

# 0.18.0: a database backup before the version changes, in backups\ next to .env (the five newest are kept). Deplex
# migrates its database when the new version starts, and going back to an earlier version needs this backup.
function Backup-Db($from) {
  if ($NoBackup) { Write-Host 'No database backup (-NoBackup)'; return }
  Push-Location $Dir
  try {
    $id = docker compose ps -q deplex-db 2>$null
    if (-not $id) {
      Write-Host 'Starting the database for the backup…'
      docker compose up -d deplex-db *> $null
      if ($LASTEXITCODE -ne 0) { Fail 'the database did not start for the backup; nothing was changed (-NoBackup updates without one)' }
    }
    $n = 0
    while ($true) {
      docker compose exec -T deplex-db pg_isready -U deplex -d deplex *> $null
      if ($LASTEXITCODE -eq 0) { break }
      $n++
      if ($n -ge 30) { Fail 'the database is not ready for the backup; nothing was changed (-NoBackup updates without one)' }
      Start-Sleep -Seconds 2
    }
    $b = Join-Path $Dir 'backups'
    New-Item -ItemType Directory -Force -Path $b | Out-Null
    $f = Join-Path $b ("deplex-db-$from-" + (Get-Date -Format 'yyyyMMdd-HHmmss') + '.dump')
    Write-Host "Backing up the database to $f"
    docker compose exec -T deplex-db pg_dump -U deplex -Fc -f /tmp/deplex-backup.dump deplex
    $ok = $LASTEXITCODE -eq 0
    if ($ok) { docker compose cp deplex-db:/tmp/deplex-backup.dump $f *> $null; $ok = $LASTEXITCODE -eq 0 }
    docker compose exec -T deplex-db rm -f /tmp/deplex-backup.dump *> $null
    if (-not $ok -or -not (Test-Path -LiteralPath $f) -or (Get-Item -LiteralPath $f).Length -eq 0) {
      Remove-Item -LiteralPath $f -ErrorAction SilentlyContinue
      Fail 'the database backup failed; nothing was changed (-NoBackup updates without one)'
    }
    Get-ChildItem -LiteralPath $b -Filter 'deplex-db-*.dump' | Sort-Object LastWriteTime -Descending | Select-Object -Skip 5 | Remove-Item -Force
  } finally {
    Pop-Location
  }
}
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
# 0.10.1: this computer's private IPv4 address in the home network (the interface with a default gateway).
function Get-LanIp {
  try {
    $cfg = Get-NetIPConfiguration -ErrorAction Stop | Where-Object { $_.IPv4DefaultGateway -and $_.NetAdapter.Status -eq 'Up' } | Select-Object -First 1
    $a = "$($cfg.IPv4Address.IPAddress)".Trim()
    if ($a -match '^(10\.|192\.168\.|172\.(1[6-9]|2[0-9]|3[01])\.)') { return $a }
  } catch {}
  return ''
}
function Get-EnvLine($file, $key) {
  ((Get-Content -LiteralPath $file) | Where-Object { $_ -like "$key=*" } | Select-Object -First 1) -replace "^$key=", ''
}
function Random-Key {
  $bytes = New-Object byte[] 24
  [Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($bytes)
  -join ($bytes | ForEach-Object { $_.ToString('x2') })
}
function Test-Domain($d) { $d -match '^[A-Za-z0-9]([A-Za-z0-9-]*[A-Za-z0-9])?(\.[A-Za-z0-9]([A-Za-z0-9-]*[A-Za-z0-9])?)+$' }
function Port-Busy($p) {
  if (Get-Command Get-NetTCPConnection -ErrorAction SilentlyContinue) { return [bool](Get-NetTCPConnection -State Listen -LocalPort $p -ErrorAction SilentlyContinue) }
  return $false
}
# COMPOSE_FILE separator: ';' on Windows, ':' elsewhere (Docker Compose's default).
$Sep = if ($env:OS -eq 'Windows_NT') { ';' } else { ':' }
$EmailSet = [bool]$Email
if ($Email -eq '-') { $Email = '' }

# Level 3: how the address reaches Deplex (0.8.0).
function Choose-Proxy {
  if (-not $script:Proxy -and $Yes -and -not $script:Domain) { $script:Proxy = 'other' }
  if (-not $script:Proxy) {
    Write-Host 'How will your address reach Deplex?'
    Write-Host '  1  First time: install a ready reverse proxy here (Traefik with a free https certificate from'
    Write-Host "     Let's Encrypt, and CrowdSec, which bans attacking addresses)"
    Write-Host '  2  I already run Traefik'
    Write-Host '  3  I use another reverse proxy (Caddy, nginx, Nginx Proxy Manager, HAProxy ...)'
    $r = Ask 'Choose 1, 2 or 3' '1' '-Proxy edge|traefik|other'
    switch -Regex ($r) { '^(1|edge)$' { $script:Proxy = 'edge' } '^(2|traefik)$' { $script:Proxy = 'traefik' } '^(3|other)$' { $script:Proxy = 'other' } default { Fail 'choose 1, 2 or 3' } }
  }
  if (-not $script:Domain -and ($script:Proxy -ne 'other' -or -not $Yes)) {
    $def = if ($script:Proxy -eq 'other') { '-' } else { '' }
    $r = Ask "Your address (domain name, e.g. media.example.org$(if ($def) { '; - to skip' }))" $def '-Domain NAME'
    $script:Domain = if ($r -eq '-') { '' } else { $r }
  }
  if (-not $script:Domain -and $script:Proxy -ne 'other') { Fail 'no domain name given (-Domain NAME)' }
  if ($script:Domain -and -not (Test-Domain $script:Domain)) { Fail "not a domain name: $($script:Domain)" }
  switch ($script:Proxy) {
    'edge' {
      docker inspect deplex-edge *> $null
      if ($LASTEXITCODE -ne 0) {
        foreach ($p in 80, 443) { if (Port-Busy $p) { Fail "port $p is already in use on this computer, probably by another reverse proxy. Use it instead: -Proxy traefik or -Proxy other" } }
      }
      if (-not $script:EmailSet) {
        $r = Ask "Email for Let's Encrypt's renewal warnings (optional, - to skip)" '-' '-Email ADDR'
        if ($r -eq '-') { $script:Email = '' } elseif ($r -match '^[^@\s]+@[^@\s]+\.[^@\s]+$') { $script:Email = $r } else { Fail "not an email address: $r" }
      }
      # P1: at home Deplex stays reachable on the home network too (TVs need no hairpin NAT).
      if (-not $script:Bind) { $script:Bind = '0.0.0.0' }
    }
    'traefik' {
      if (-not $script:TraefikNetwork) { $script:TraefikNetwork = 'traefik' }
      if (-not $script:TraefikResolver) { $script:TraefikResolver = 'letsencrypt' }
      if (-not $script:TraefikEntrypoint) { $script:TraefikEntrypoint = 'websecure' }
      docker network inspect $script:TraefikNetwork *> $null
      if ($LASTEXITCODE -ne 0) { Fail "Docker network '$($script:TraefikNetwork)' not found: give your Traefik's network with -TraefikNetwork NAME" }
      if (-not $script:Bind) { $script:Bind = '127.0.0.1' }
    }
    default {
      # 0.21.1: Deplex must know the proxy, or every family member looks like one address (the proxy's): the
      # sign-in rate limit would then be shared and the home network not recognised.
      # An explicit -Bind to the network without -ProxyHost: nobody is trusted (as before 0.21.1).
      if (-not $script:ProxyHost -and $script:Bind -and $script:Bind -notlike '127.*') { $script:ProxyHost = 'none' }
      if (-not $script:ProxyHost -and -not $Yes) {
        Write-Host 'Where does your reverse proxy run?'
        Write-Host '  1  On this computer (also: in this same container or VM). Deplex listens only on 127.0.0.1.'
        Write-Host "  2  On another computer. Deplex listens on the network; give that computer's address."
        $r = Ask 'Choose 1 or 2' '1' '-ProxyHost gateway|ADDR'
        switch -Regex ($r) {
          '^(1|gateway)$' { $script:ProxyHost = 'gateway' }
          '^2$' { $script:ProxyHost = Ask "The reverse proxy's IPv4 address" '' '-ProxyHost ADDR' }
          '^\d+\.\d+\.\d+\.\d+$' { $script:ProxyHost = $r }
          default { Fail 'choose 1 or 2' }
        }
        if ($script:ProxyHost -notmatch '^(gateway|\d+\.\d+\.\d+\.\d+)$') { Fail "not an IPv4 address: $($script:ProxyHost)" }
      }
      if (-not $script:ProxyHost) { $script:ProxyHost = 'gateway' }
      if ($script:ProxyHost -eq 'none') {
        $script:ProxyHost = ''
        Write-Host "Note: Deplex listens on $($script:Bind) and trusts no reverse proxy, so it sees every visitor as the proxy's address."
        Write-Host "Give the proxy's address with -ProxyHost ADDR."
      } elseif ($script:ProxyHost -eq 'gateway') {
        if (-not $script:Bind) { $script:Bind = '127.0.0.1' }
        if ($script:Bind -notlike '127.*') { Fail "with the reverse proxy on this computer Deplex listens on 127.0.0.1 (-Bind $($script:Bind) would let other machines pose as your proxy); give the proxy's address with -ProxyHost instead" }
      } elseif (-not $script:Bind) { $script:Bind = '0.0.0.0' }
    }
  }
}
function Write-Proxy($file) {
  Set-EnvLine $file 'DEPLEX_PROXY' $script:Proxy
  if ($script:Domain) {
    Set-EnvLine $file 'DEPLEX_HOST' $script:Domain
    Set-EnvLine $file 'DEPLEX_PUBLIC_URL' "https://$($script:Domain)"
  }
  switch ($script:Proxy) {
    'edge' {
      if (-not (Get-EnvLine $file 'DEPLEX_EDGE_BOUNCER_KEY')) { Set-EnvLine $file 'DEPLEX_EDGE_BOUNCER_KEY' (Random-Key) }
      if (-not (Get-EnvLine $file 'DEPLEX_EDGE_READ_KEY')) { Set-EnvLine $file 'DEPLEX_EDGE_READ_KEY' (Random-Key) }
      Set-EnvLine $file 'DEPLEX_EDGE_EMAIL' $script:Email
      if ($script:EdgeBehind -eq 'none') {
        Set-EnvLine $file 'DEPLEX_EDGE_PROXY_PROTOCOL' ''
        Set-EnvLine $file 'DEPLEX_EDGE_CHALLENGE' ''
      } elseif ($script:EdgeBehind) {
        Set-EnvLine $file 'DEPLEX_EDGE_PROXY_PROTOCOL' $script:EdgeBehind
        Set-EnvLine $file 'DEPLEX_EDGE_CHALLENGE' 'tlschallenge=true'
      }
    }
    'traefik' {
      Set-EnvLine $file 'DEPLEX_TRAEFIK_NETWORK' $script:TraefikNetwork
      Set-EnvLine $file 'DEPLEX_TRAEFIK_RESOLVER' $script:TraefikResolver
      Set-EnvLine $file 'DEPLEX_TRAEFIK_ENTRYPOINT' $script:TraefikEntrypoint
    }
  }
  # The bundled proxy and Traefik overlays name their proxy themselves.
  if ($script:Proxy -eq 'other') { Set-EnvLine $file 'DEPLEX_PROXY_HOST' $script:ProxyHost }
  elseif (Get-EnvLine $file 'DEPLEX_PROXY_HOST') { Set-EnvLine $file 'DEPLEX_PROXY_HOST' '' }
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
    Write-Host '  3  At your own address such as https://media.example.org, behind a reverse proxy: open to the'
    Write-Host '     internet, or only on your home network and VPN (your own DNS name and certificate)'
    $r = Ask 'Choose 1, 2 or 3' '1' '-Access home|vpn|domain'
    switch -Regex ($r) { '^(1|home)$' { $script:Access = 'home' } '^(2|vpn)$' { $script:Access = 'vpn' } '^(3|domain)$' { $script:Access = 'domain' } default { Fail 'choose 1, 2 or 3' } }
  }
  if ($script:Access -eq 'domain') { Write-Host ''; Choose-Proxy }
  if (-not $script:Bind) { $script:Bind = if ($script:Access -eq 'domain') { '127.0.0.1' } else { '0.0.0.0' } }
  if ($script:Access -ne 'home' -and -not $script:VpnNetwork) {
    Write-Host 'Networks that count as home (full quality, home-only links, casting to TVs): your VPN, and comma'
    Write-Host 'separated your home network too, e.g. 192.168.1.0/24,100.64.0.0/10. Tailscale, Headscale and NetBird'
    Write-Host 'use 100.64.0.0/10.'
    $def = if ($script:Access -eq 'vpn') { '100.64.0.0/10' } else { '-' }
    $r = Ask 'Home networks (- to skip)' $def '-HomeNetwork CIDR'
    if ($r -eq '-') { $script:VpnNetwork = '' } elseif ($r -notmatch '^[0-9a-fA-F.:/,]+$') { Fail "not a network: $r" } else { $script:VpnNetwork = $r }
  }
  Write-Host ''
}

if ($Access -and $Access -notin 'home', 'vpn', 'domain') { Fail '-Access is home, vpn or domain' }
if ($Bind -and $Bind -notmatch '^[0-9.]+$') { Fail '-Bind is an IPv4 address such as 127.0.0.1 or 0.0.0.0' }
if ($VpnNetwork -and $VpnNetwork -notmatch '^[0-9a-fA-F.:/,]+$') { Fail '-HomeNetwork is a network such as 192.168.1.0/24,100.64.0.0/10' }
if ($ProxyHost -and $ProxyHost -notmatch '^(gateway|\d+\.\d+\.\d+\.\d+)$') { Fail '-ProxyHost is gateway or an IPv4 address' }
if ($ProxyHost -and $Proxy -and $Proxy -ne 'other') { Fail '-ProxyHost goes with -Proxy other' }
if ($ProxyHost) { $Proxy = 'other' }
if ($Proxy -and $Proxy -notin 'edge', 'traefik', 'other') { Fail '-Proxy is edge, traefik or other' }
if ($Proxy -and $Access -and $Access -ne 'domain') { Fail '-Proxy goes with -Access domain' }
if ($EdgeBehind -and $EdgeBehind -notmatch '^(none|\d+\.\d+\.\d+\.\d+)$') { Fail '-EdgeBehind is an IPv4 address (or none)' }
if ($EdgeBehind -and $Proxy -ne 'edge') { Fail '-EdgeBehind goes with -Proxy edge' }
if ($Proxy) { $Access = 'domain' }
if ($Domain -and -not (Test-Domain $Domain)) { Fail '-Domain is a name such as media.example.org' }
if ($Email -and $Email -notmatch '^[^@\s]+@[^@\s]+\.[^@\s]+$') { Fail '-Email is an address such as you@example.org (or - for none)' }
if ($Radio -and $Radio -notin 'on', 'off') { Fail '-Radio is on or off' }
if ($RadioRecording -and $RadioRecording -notin 'on', 'off') { Fail '-RadioRecording is on or off' }
if ($RadioLive -and $RadioLive -notin 'on', 'off') { Fail '-RadioLive is on or off' }
if ($RadioPodcasts -and $RadioPodcasts -notin 'on', 'off') { Fail '-RadioPodcasts is on or off' }
if ($AI -and $AI -notin 'on', 'off') { Fail '-AI is on or off' }
$AiRemoved = $false
# 0.16.0: optional overlays that can be added later (the reverse proxy and Radiopaja have their own parameters).
$Overlays = 'nvidia', 'intel', 'livetv', 'livetv-fi', 'livetv-teksti', 'adbreaks', 'arr', 'sonarr'
function Overlay-Of($n, $param) {
  $n = ($n -replace '^compose\.', '') -replace '\.yaml$', ''
  if ($n -notin $Overlays) { Fail "$param is one of: $($Overlays -join ' ')" }
  "compose.$n.yaml"
}
$OvAdd = @($AddOverlay | ForEach-Object { $_ -split '[,\s]+' } | Where-Object { $_ } | ForEach-Object { Overlay-Of $_ '-AddOverlay' })
$OvDel = @($RemoveOverlay | ForEach-Object { $_ -split '[,\s]+' } | Where-Object { $_ } | ForEach-Object { Overlay-Of $_ '-RemoveOverlay' })
# Sonarr's missing episodes go through the arr bridge.
if ($OvAdd -contains 'compose.sonarr.yaml' -and $OvAdd -notcontains 'compose.arr.yaml') { $OvAdd = @('compose.arr.yaml') + $OvAdd }
foreach ($v in $TraefikNetwork, $TraefikResolver, $TraefikEntrypoint) { if ($v -and $v -notmatch '^[A-Za-z0-9_.-]+$') { Fail 'Traefik names are letters, digits, . _ -' } }

# 0.42.0: -Check: is this computer ready? Changes nothing and downloads nothing.
function Invoke-Check {
  $script:Fails = 0
  function C-Ok($t) { Write-Host "OK    $t" }
  function C-Warn($t) { Write-Host "WARN  $t" }
  function C-Fail($t) { Write-Host "FAIL  $t"; $script:Fails++ }
  Write-Host 'Deplex check (changes nothing)'
  Write-Host ''
  $dockerOk = $false
  if (-not (Get-Command docker -ErrorAction SilentlyContinue)) { C-Fail 'Docker is not installed: install Docker Desktop with the WSL 2 backend' }
  else {
    docker info *> $null
    if ($LASTEXITCODE -ne 0) { C-Fail 'Docker is not running: start Docker Desktop' }
    else {
      $dockerOk = $true; C-Ok 'Docker is running'
      docker compose version *> $null
      if ($LASTEXITCODE -eq 0) { C-Ok 'Docker Compose v2' } else { C-Fail "Docker Compose v2 is missing (the 'docker compose' command): update Docker Desktop" }
    }
  }
  $d = $Dir
  while ($d -and -not (Test-Path -LiteralPath $d)) { $d = Split-Path -Parent $d }
  if ($d) {
    try {
      $gb = [math]::Floor((Get-Item -LiteralPath $d).PSDrive.Free / 1GB)
      if ($gb -lt 10) { C-Warn "free disk at ${d}: $gb GB (10 GB or more is recommended)" } else { C-Ok "free disk at ${d}: $gb GB" }
    } catch {}
  }
  $envFile = Join-Path $Dir '.env'
  if (Test-Path -LiteralPath $envFile) {
    C-Ok "installed already: Deplex $(Get-EnvLine $envFile 'DEPLEX_VERSION') in ${Dir}; running the installer updates it and keeps the settings"
  } else {
    if ($dockerOk) {
      $p = docker inspect -f '{{index .Config.Labels "com.docker.compose.project.working_dir"}}' deplex 2>$null
      if ($LASTEXITCODE -eq 0 -and $p) { C-Fail "Deplex already runs from ${p}: use -Dir `"$p`"" }
      else {
        docker volume inspect deplex_deplex-db *> $null
        if ($LASTEXITCODE -eq 0) { C-Fail 'data of an earlier installation is still here (volume deplex_deplex-db): use its folder with -Dir, or see docs/install.md, Uninstalling' }
        else { C-Ok 'no earlier Deplex on this computer' }
      }
    }
    $n = if ($Port) { $Port } else { 8080 }
    if (Port-Busy $n) { C-Fail "port $n is in use: choose another with -Port" } else { C-Ok "port $n is free" }
    if (-not $Media) { C-Warn 'media folder not given (-Media PATH)' }
  }
  foreach ($m in @($Media) + @($MediaExtra | ForEach-Object { $_ -split ',' })) {
    if ([string]::IsNullOrWhiteSpace($m)) { continue }
    $m = $m.Trim()
    if (-not (Test-Path -LiteralPath $m -PathType Container)) { C-Fail "media folder does not exist: $m"; continue }
    try {
      $k = @(Get-ChildItem -LiteralPath $m -Directory -ErrorAction Stop | Where-Object { $_.Name -notmatch '^[.@]' }).Count
      if ($k -eq 0) { C-Warn "media folder has no subfolders: $m (one per library, such as movies\ and shows\)" } else { C-Ok "media folder: $m ($k subfolders)" }
    } catch { C-Fail "media folder cannot be read: $m" }
  }
  if ($Proxy -eq 'edge') {
    foreach ($n in 80, 443) { if (Port-Busy $n) { C-Fail "port $n is in use: -Proxy edge needs 80 and 443. If another proxy runs here, use -Proxy traefik or other" } else { C-Ok "port $n is free" } }
    C-Warn '-Proxy edge: the DNS name must point here, and the router must forward 80 and 443 to this computer; this check cannot see that'
  }
  if ($Proxy -eq 'traefik' -and $dockerOk) {
    $n = if ($TraefikNetwork) { $TraefikNetwork } else { 'traefik' }
    docker network inspect $n *> $null
    if ($LASTEXITCODE -eq 0) { C-Ok "Traefik's network $n" } else { C-Fail "Docker network '$n' not found: give your Traefik's network with -TraefikNetwork" }
  }
  Write-Host ''
  if ($script:Fails -gt 0) { Fail "$($script:Fails) thing(s) to fix first. Nothing was changed." }
  Write-Host 'Ready. Nothing was changed.'
}
if ($Check) { Invoke-Check; return }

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
  # 0.10.1: an earlier installation's database (the Compose project is "deplex" whatever the folder) would be
  # reused with this install's new password, and Deplex would not start. Stop before writing anything.
  # Checked before the folder is made; a container from another folder gets its own message below.
  $vanha = $false
  if (-not (Test-Path -LiteralPath (Join-Path $Dir '.env'))) {
    docker inspect deplex *> $null; $kontti = ($LASTEXITCODE -eq 0)
    docker volume inspect deplex_deplex-db *> $null; $vanha = (-not $kontti) -and ($LASTEXITCODE -eq 0)
  }
  if ($vanha) {
    Write-Host "An earlier Deplex installation left its data on this computer (Docker volume deplex_deplex-db)."
    Write-Host "A new installation would find it with a new password, and Deplex would not start."
    Write-Host "  To keep that data: run this script with the folder that has its .env file: -Dir FOLDER"
    Write-Host "  To start over, delete the old data for good (accounts, profiles, watching history; your media files stay):"
    Write-Host "    docker volume ls -q --filter label=com.docker.compose.project=deplex | ForEach-Object { docker volume rm `$_ }"
    Fail "an earlier installation's data is still here; nothing was changed"
  }
  New-Item -ItemType Directory -Force -Path $Dir | Out-Null
  $Dir = (Resolve-Path -LiteralPath $Dir).Path
  $EnvFile = Join-Path $Dir '.env'
  $FirstInstall = -not (Test-Path -LiteralPath $EnvFile)
  if (Test-Path -LiteralPath $EnvFile) {
    $lines = @(Get-Content -LiteralPath $EnvFile)
    $old = ($lines | Where-Object { $_ -like 'DEPLEX_VERSION=*' } | Select-Object -First 1) -replace '^DEPLEX_VERSION=', ''
    if ($old -eq $Tag) {
      Write-Host "Deplex $Tag is already installed in ${Dir}: making sure it runs"
    } else {
      Write-Host "Updating $Dir from $(if ($old) { $old } else { '?' }) to $Tag"
      $r = Ask 'Continue' 'yes' '-Yes'
      if ($r -notmatch '^(y|yes|k|kyllä)$') { Fail 'cancelled, nothing changed' }
      if ($old) { Backup-Db $old }
    }
    $out = @(); $done = $false
    foreach ($l in $lines) { if ($l -like 'DEPLEX_VERSION=*') { $out += "DEPLEX_VERSION=$Tag"; $done = $true } else { $out += $l } }
    if (-not $done) { $out += "DEPLEX_VERSION=$Tag" }
    [IO.File]::WriteAllLines($EnvFile, [string[]]$out)
    if ($Proxy) {
      if (-not $Domain) { $Domain = Get-EnvLine $EnvFile 'DEPLEX_HOST' }
      if ($Proxy -eq 'other' -and -not $ProxyHost -and -not $Bind) { $ProxyHost = Get-EnvLine $EnvFile 'DEPLEX_PROXY_HOST' }
      Choose-Proxy
      Write-Proxy $EnvFile
      Write-Host "Reverse proxy: $Proxy for https://$Domain"
    }
    if ($Access -or $Bind) {
      if (-not $Access) { $Access = Get-EnvLine $EnvFile 'DEPLEX_ACCESS' }
      if (-not $Access) { $Access = 'home' }
      if (-not $Bind) { $Bind = if ($Access -eq 'domain') { '127.0.0.1' } else { '0.0.0.0' } }
      Set-EnvLine $EnvFile 'DEPLEX_ACCESS' $Access
      Set-EnvLine $EnvFile 'DEPLEX_BIND' $Bind
      if ($VpnNetwork) { Set-EnvLine $EnvFile 'DEPLEX_HOME_NETWORKS' $VpnNetwork }
      # Leaving level 3: the reverse proxy's overlay goes (its containers are removed below as orphans).
      if ($Access -ne 'domain' -and (Get-EnvLine $EnvFile 'DEPLEX_PROXY')) {
        Set-EnvLine $EnvFile 'DEPLEX_PROXY' ''
        if (Get-EnvLine $EnvFile 'DEPLEX_PROXY_HOST') { Set-EnvLine $EnvFile 'DEPLEX_PROXY_HOST' '' }
      }
      Write-Host "Access level: $Access (listening on $Bind)"
    }
    $Access = Get-EnvLine $EnvFile 'DEPLEX_ACCESS'; $Bind = Get-EnvLine $EnvFile 'DEPLEX_BIND'
    $Proxy = Get-EnvLine $EnvFile 'DEPLEX_PROXY'; $Domain = Get-EnvLine $EnvFile 'DEPLEX_HOST'; $TraefikNetwork = Get-EnvLine $EnvFile 'DEPLEX_TRAEFIK_NETWORK'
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
    if (-not $PSBoundParameters.ContainsKey('MediaExtra') -and -not $Yes) {
      $r = Ask 'Other media folders or disks, e.g. a second drive (optional; up to three, separated by commas)' '' '-MediaExtra PATH'
      if ($r) { $MediaExtra = @($r -split ',') }
    }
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
    if ($Proxy) { Write-Proxy $EnvFile }
    Write-Host "Settings written to $EnvFile"
  }
  # 0.10.1: the home network address for the wizard (not with level 3: the address there is the domain).
  $Lan = if ($Access -ne 'domain') { Get-LanIp } else { '' }
  if ($Lan) { Set-EnvLine $EnvFile 'DEPLEX_LAN_URL' "http://${Lan}:$Port" }
  elseif (Get-EnvLine $EnvFile 'DEPLEX_LAN_URL') { Set-EnvLine $EnvFile 'DEPLEX_LAN_URL' '' }
  $HomeUrl = if ($Lan) { "http://${Lan}:$Port" } else { "http://<this computer's IP>:$Port" }
  # 0.9.0: extra media folders or disks → DEPLEX_MEDIA_PATH_2…4 (the first free place; one already there is kept).
  $main = Get-EnvLine $EnvFile 'DEPLEX_MEDIA_PATH'
  foreach ($x in ($MediaExtra | ForEach-Object { $_ -split ',' } | ForEach-Object { $_.Trim() } | Where-Object { $_ })) {
    if (-not (Test-Path -LiteralPath $x -PathType Container)) { Fail "the extra media folder does not exist: $x" }
    $x = (Resolve-Path -LiteralPath $x).Path -replace '\\', '/'
    if ($x -eq $main) { continue }
    $free = $null; $same = $false
    foreach ($n in 2, 3, 4) {
      $cur = Get-EnvLine $EnvFile "DEPLEX_MEDIA_PATH_$n"
      if ($cur -eq $x) { $same = $true; break }
      if (-not $cur -and -not $free) { $free = $n }
    }
    if ($same) { continue }
    if (-not $free) { Fail "at most three extra media folders (DEPLEX_MEDIA_PATH_2 … _4 are in use in $EnvFile)" }
    Set-EnvLine $EnvFile "DEPLEX_MEDIA_PATH_$free" $x
    Write-Host "Extra media folder: $x (seen as /media$free; pick it in Administration → Libraries)"
  }
  # 0.15.0: Radiopaja. Recording a broadcast may be restricted where you live: the notice is shown before the question.
  $radioNotice = {
    Write-Host ''
    Write-Host 'Radiopaja — read this before you choose:'
    Write-Host '  The song recorder records a wished song from your radio channels when it plays, into the music library'
    Write-Host '  Radiopaja. Recording radio broadcasts may be restricted where you live: check the laws and regulations'
    Write-Host "  that apply to you (copyright, copying for private use, the broadcasters' terms) before you turn it on."
    Write-Host '  You are responsible for how you use your own Deplex server.'
    Write-Host '  Choose each part separately. Live radio and podcasts do not record anything.'
  }
  # One part of Radiopaja: variable, option value (on/off/empty), question, default, option name.
  $radioPart = {
    param($name, $value, $question, $default, $option)
    if ($value -eq 'on') { Set-EnvLine $EnvFile $name '1'; return }
    if ($value -eq 'off') { Set-EnvLine $EnvFile $name '0'; return }
    if (Get-EnvLine $EnvFile $name) { return }
    $r = Ask "$question yes/no" $default "$option on|off"
    Set-EnvLine $EnvFile $name $(if ($r -match '^(y|yes|k|kyllä)$') { '1' } else { '0' })
  }
  if (-not $Radio -and -not (Get-EnvLine $EnvFile 'DEPLEX_RADIO')) {
    $r = Ask 'Add Radiopaja (song recorder, live radio, podcasts — you choose each)? yes/no' 'no' '-Radio on|off'
    $Radio = if ($r -match '^(y|yes|k|kyllä)$') { 'on' } else { 'off' }
  }
  if ($Radio -eq 'on') { Set-EnvLine $EnvFile 'DEPLEX_RADIO' '1' } elseif ($Radio -eq 'off') { Set-EnvLine $EnvFile 'DEPLEX_RADIO' '0' }
  if ((Get-EnvLine $EnvFile 'DEPLEX_RADIO') -eq '1') {
    if (-not (Get-EnvLine $EnvFile 'DEPLEX_RADIO_KEY')) { Set-EnvLine $EnvFile 'DEPLEX_RADIO_KEY' (Random-Key) }
    $unset = -not (Get-EnvLine $EnvFile 'DEPLEX_RADIO_RECORDING') -or -not (Get-EnvLine $EnvFile 'DEPLEX_RADIO_LIVE') -or -not (Get-EnvLine $EnvFile 'DEPLEX_RADIO_PODCASTS')
    if ($unset -or ($RadioRecording -eq 'on' -and (Get-EnvLine $EnvFile 'DEPLEX_RADIO_RECORDING') -ne '1')) { & $radioNotice }
    & $radioPart 'DEPLEX_RADIO_RECORDING' $RadioRecording '  [ ] Song recorder: record wished songs from the radio channels?' 'no' '-RadioRecording'
    & $radioPart 'DEPLEX_RADIO_LIVE' $RadioLive '  [ ] Live radio: listen to the channels with a guide?' 'yes' '-RadioLive'
    & $radioPart 'DEPLEX_RADIO_PODCASTS' $RadioPodcasts '  [ ] Podcasts: RSS subscriptions (one example feed to start; remove it any time)?' 'yes' '-RadioPodcasts'
    $parts = @()
    if ((Get-EnvLine $EnvFile 'DEPLEX_RADIO_RECORDING') -eq '1') { $parts += 'song recorder' }
    if ((Get-EnvLine $EnvFile 'DEPLEX_RADIO_LIVE') -eq '1') { $parts += 'live radio' }
    if ((Get-EnvLine $EnvFile 'DEPLEX_RADIO_PODCASTS') -eq '1') { $parts += 'podcasts' }
    if ($parts.Count -eq 0) {
      Set-EnvLine $EnvFile 'DEPLEX_RADIO' '0'
      Write-Host 'Radiopaja: no part chosen, so Radiopaja stays off (change: -Radio on with -RadioLive on, for example)'
    } else {
      Write-Host ("Radiopaja: on — " + ($parts -join ', ') + ' (change: -RadioRecording, -RadioLive, -RadioPodcasts on|off)')
    }
  }
  # 0.38.0: AI search by meaning is never added by itself: asked only on a first install (default no).
  $aiCur = Get-EnvLine $EnvFile 'DEPLEX_AI'
  if (-not $AI -and -not $aiCur) {
    if ($FirstInstall) {
      Write-Host ''
      Write-Host 'AI search by meaning (optional): finds films and series from a description, for example'
      Write-Host '  "the film about a lonely robot". The model runs on this computer only (about 1.5 GB of disk,'
      Write-Host '  200-700 MB of memory) and has no internet access: searches and your library stay here.'
      $r = Ask 'Add AI search? yes/no' 'no' '-AI on|off'
      $AI = if ($r -match '^(y|yes|k|kyllä)$') { 'on' } else { 'off' }
    } else { $AI = 'off' }
  }
  if ($AI -eq 'on') { Set-EnvLine $EnvFile 'DEPLEX_AI' '1' }
  elseif ($AI -eq 'off') { if ($aiCur -eq '1') { $AiRemoved = $true }; Set-EnvLine $EnvFile 'DEPLEX_AI' '0' }
  if ((Get-EnvLine $EnvFile 'DEPLEX_AI') -eq '1') { Write-Host 'AI search: added (remove: -AI off)' }
  else { Write-Host 'AI search: not added (add later: -AI on — see Administration → Server settings → AI)' }
  # The overlays in use: the reverse proxy's and Radiopaja's from .env, and since 0.16.0 every other overlay already in
  # COMPOSE_FILE (GPU, live TV, Sonarr …), with -AddOverlay / -RemoveOverlay applied.
  $OvOld = Get-EnvLine $EnvFile 'COMPOSE_FILE'
  $files = @('compose.yaml')
  switch (Get-EnvLine $EnvFile 'DEPLEX_PROXY') { 'edge' { $files += 'compose.edge.yaml' } 'traefik' { $files += 'compose.traefik.yaml' } }
  if ((Get-EnvLine $EnvFile 'DEPLEX_RADIO') -eq '1') { $files += 'compose.radio.yaml' }
  if ((Get-EnvLine $EnvFile 'DEPLEX_AI') -eq '1') { $files += 'compose.ai.yaml' }
  $old = @("$OvOld" -split '[;:]' | Where-Object { $_ })
  foreach ($x in @($old + $OvAdd)) {
    if ($x -in 'compose.yaml', 'compose.edge.yaml', 'compose.traefik.yaml', 'compose.radio.yaml', 'compose.ai.yaml') { continue }
    if ($OvDel -contains $x -or $files -contains $x) { continue }
    $files += $x
  }
  Set-EnvLine $EnvFile 'COMPOSE_FILE' ($files -join $Sep)
  # 0.18.0: how and where Deplex was installed, for the update command in Administration → Status → Updates.
  Set-EnvLine $EnvFile 'DEPLEX_INSTALL_METHOD' 'ps1'
  Set-EnvLine $EnvFile 'DEPLEX_INSTALL_DIR' (Resolve-Path -LiteralPath $Dir).Path
  $extra = @($files | ForEach-Object { if ($_ -match '^compose\.(.+)\.yaml$') { $Matches[1] } } | Where-Object { $_ -notin 'edge', 'traefik', 'radio', 'ai' })
  if ($extra.Count -or $OvAdd.Count -or $OvDel.Count) {
    $shown = if ($extra.Count) { $extra -join ' ' } else { 'none' }
    Write-Host "Optional parts: $shown (change: -AddOverlay / -RemoveOverlay NAME)"
  }
  $target = Join-Path $Dir 'compose.yaml'
  if ((Test-Path -LiteralPath $target) -and ((Sha256 $target) -ne (Sha256 $NewCompose))) {
    Copy-Item -LiteralPath $target -Destination (Join-Path $Dir 'compose.yaml.previous') -Force
  }
  Copy-Item -LiteralPath $NewCompose -Destination $target -Force
  # 0.8.0: the overlays, from the same release and checked the same way. 0.16.0: every overlay in COMPOSE_FILE is
  # refreshed, so it always matches compose.yaml; a file of your own (not in the release) is kept as it is.
  $overlays = @($files | Where-Object { $_ -ne 'compose.yaml' })
  foreach ($overlay in $overlays) {
    $new = Join-Path $Tmp $overlay
    $inRelease = if ($Compose) {
      Test-Path -LiteralPath (Join-Path (Split-Path -Parent (Resolve-Path -LiteralPath $Compose).Path) $overlay)
    } else {
      [bool](Get-Content -LiteralPath $sums | Where-Object { $_ -match ('^\s*[0-9a-fA-F]{64}\s+\*?' + [regex]::Escape($overlay) + '\s*$') })
    }
    if (-not $inRelease) {
      if (-not (Test-Path -LiteralPath (Join-Path $Dir $overlay))) {
        if ($OvAdd.Count -or $OvDel.Count) { Set-EnvLine $EnvFile 'COMPOSE_FILE' $OvOld }
        Fail "COMPOSE_FILE in $EnvFile lists $overlay, but there is no such file in $Dir or in release $Version"
      }
      Write-Host "Kept your own $overlay (not part of the release)"
      continue
    }
    if ($Compose) {
      $src = Join-Path (Split-Path -Parent (Resolve-Path -LiteralPath $Compose).Path) $overlay
      if (-not (Test-Path -LiteralPath $src)) { Fail "no such file: $src" }
      Copy-Item -LiteralPath $src -Destination $new
    } else {
      try { Fetch "$base/$overlay" $new } catch { Fail "could not download $overlay for $Version" }
      $w = (Get-Content -LiteralPath $sums | Where-Object { $_ -match ('^\s*([0-9a-fA-F]{64})\s+\*?' + [regex]::Escape($overlay) + '\s*$') } | Select-Object -First 1)
      if (-not $w) { Fail "$overlay is not listed in the release's SHA256SUMS (the bundled reverse proxy needs Deplex 0.8.0 or later)" }
      if ((Sha256 $new) -ne ($w.Trim() -split '\s+')[0].ToLowerInvariant()) { Fail "$overlay does not match SHA256SUMS: the download is damaged or altered" }
    }
    Copy-Item -LiteralPath $new -Destination (Join-Path $Dir $overlay) -Force
  }
} finally {
  Remove-Item -Recurse -Force -LiteralPath $Tmp -ErrorAction SilentlyContinue
}

# 4. Start
Push-Location $Dir
try {
  # An added or removed overlay is checked before anything restarts: if it needs settings first, nothing changes.
  if ($OvAdd.Count -or $OvDel.Count) {
    docker compose config -q
    if ($LASTEXITCODE -ne 0) {
      Set-EnvLine $EnvFile 'COMPOSE_FILE' $OvOld
      Fail 'the optional parts above need settings first (see the error from Docker Compose and docs/install.md: Optional parts); COMPOSE_FILE is unchanged'
    }
  }
  if (-not $NoPull) {
    Write-Host 'Downloading images (about 1 GB the first time)...'
    docker compose pull
    if ($LASTEXITCODE -ne 0) { Fail 'downloading the images failed' }
  }
  # -RemoveOrphans: containers of an overlay no longer in use (e.g. the bundled reverse proxy) are removed.
  docker compose up -d --remove-orphans
  if ($LASTEXITCODE -ne 0) { Fail 'starting Deplex failed' }
  # 0.38.0: AI removed: the model is deleted too (the core deletes its AI data from the database when it starts).
  if ($AiRemoved) {
    docker volume rm deplex_deplex-ai-models 2>&1 | Out-Null
    Write-Host 'AI search removed: the model server and the model are gone; Deplex deletes its AI data when it starts.'
  }
} finally { Pop-Location }

Write-Host ''
Write-Host 'Waiting for Deplex to start (up to 3 minutes)...'
$Url = "http://localhost:$Port"
# With your own Traefik, Deplex has no port on this computer: read its state from Docker instead.
if ($Proxy -eq 'traefik') { $Url = "https://$Domain" }
$token = ''; $needs = $null
for ($i = 0; $i -lt 90; $i++) {
  if ($Proxy -eq 'traefik') {
    $m = (docker logs deplex 2>&1 | Out-String) | Select-String -Pattern 'Setup token: ([A-Za-z0-9_-]+)' -AllMatches
    if ($m -and $m.Matches.Count -gt 0) { $token = $m.Matches[$m.Matches.Count - 1].Groups[1].Value; $needs = $true; break }
    if (((docker inspect -f '{{.State.Health.Status}}' deplex 2>$null) | Out-String).Trim() -eq 'healthy') { $needs = $false; break }
    Start-Sleep -Seconds 2; continue
  }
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
  if ($Domain) { Write-Host "  https://$Domain/setup   (from other computers, once your address works)" }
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
    if ($Proxy -eq 'edge') {
      Write-Host "Your address: https://$Domain    Bundled reverse proxy: Traefik (deplex-edge) and CrowdSec (deplex-crowdsec)."
      Write-Host 'For the certificate, two things must be ready:'
      Write-Host "  - the domain's DNS (an A record) points to your home connection's public address;"
      if ((Get-EnvLine $EnvFile 'DEPLEX_EDGE_CHALLENGE') -eq 'tlschallenge=true') {
        Write-Host "  - the proxy at $(Get-EnvLine $EnvFile 'DEPLEX_EDGE_PROXY_PROTOCOL') passes $Domain on port 443 to this computer, encrypted and with the PROXY protocol."
      } else {
        Write-Host "  - your router forwards ports 80 and 443 (only those, never $Port) to this computer."
      }
      $wait = 120; if ($env:DEPLEX_EDGE_WAIT -match '^[0-9]+$') { $wait = [int]$env:DEPLEX_EDGE_WAIT }
      if ($wait -gt 0) {
        Write-Host "Checking https://$Domain (up to $wait seconds)..."
        $okHttps = $false
        for ($j = 0; $j * 5 -lt $wait; $j++) {
          curl.exe -fsS -o NUL --max-time 5 --resolve "${Domain}:443:127.0.0.1" "https://$Domain/healthz" 2>$null
          if ($LASTEXITCODE -eq 0) { $okHttps = $true; break }
          Start-Sleep -Seconds 5
        }
        if ($okHttps) { Write-Host "https://$Domain works with a trusted certificate." }
        else {
          Write-Host "No trusted certificate yet. Let's Encrypt retries by itself; Administration -> Status shows the state."
          Write-Host 'Most often the DNS or the port forwarding is not ready, or your connection has no public address (CGNAT).'
        }
      }
      if ($Bind -eq '0.0.0.0') { Write-Host "At home Deplex also answers at http://<this computer's IP>:$Port." }
      Write-Host "Guide: $Guide#level-3-your-own-domain"
    } elseif ($Proxy -eq 'traefik') {
      Write-Host "Deplex is connected to your Traefik (network $TraefikNetwork) at https://$Domain; it has no port of its own."
      Write-Host "Guide: $Guide#traefik"
    } else {
      $ph = Get-EnvLine $EnvFile 'DEPLEX_PROXY_HOST'
      if (-not $ph -or $ph -eq 'gateway') {
        Write-Host "Deplex listens only on this computer (${Bind}:$Port). Point your reverse proxy at http://127.0.0.1:$Port,"
        Write-Host 'for example in Caddy:'
        $up = '127.0.0.1'
      } else {
        Write-Host "Deplex listens at ${Bind}:$Port and believes the client address only from $ph. Let only $ph reach"
        Write-Host "port $Port (a firewall rule), and point your reverse proxy at http://<this computer's IP>:$Port, e.g. in Caddy:"
        $up = Get-LanIp; if (-not $up) { $up = "<this computer's IP>" }
      }
      $d = if ($Domain) { $Domain } else { 'media.example.org' }
      Write-Host ''
      Write-Host "  $d {"
      Write-Host "      reverse_proxy ${up}:$Port {"
      Write-Host '          header_up X-Real-Ip {client_ip}'
      Write-Host '      }'
      Write-Host '  }'
      Write-Host ''
      Write-Host 'Then set the address in the setup wizard. Guide (internal-only names, certificates, a proxy in front of'
      Write-Host "another proxy, CrowdSec): $Guide#your-own-reverse-proxy"
    }
  }
  'vpn' {
    Write-Host "At home: $HomeUrl    On your VPN: http://<this computer's VPN address>:$Port"
    Write-Host "(allow Docker through the firewall)    VPN guide: $Guide#level-2-vpn"
  }
  default {
    Write-Host "Other devices at home: $HomeUrl (allow Docker through the firewall)"
    Write-Host "Never forward port $Port to the internet. Away from home: $Guide"
  }
}
Write-Host "Folder: $Dir    Update later: run this script again.    Stop: cd `"$Dir`"; docker compose stop"
