<#
Deplex doctor: a report of a Deplex installation for troubleshooting (Windows). It only reads.

  powershell -ExecutionPolicy Bypass -File deplex-doctor.ps1 [-Dir FOLDER]     # default %USERPROFILE%\deplex

Left out or hidden: passwords, keys and tokens, names of people, devices, libraries and titles, e-mail and IP addresses,
domains and file paths of media. Read the report before you share it.
#>
param([string]$Dir = $(if ($env:DEPLEX_DIR) { $env:DEPLEX_DIR } else { Join-Path $HOME 'deplex' }))
$EnvFile = Join-Path $Dir '.env'
function Val($k) {
  if (-not (Test-Path -LiteralPath $EnvFile)) { return '' }
  $l = @(Get-Content -LiteralPath $EnvFile | Where-Object { $_ -like "$k=*" }) | Select-Object -Last 1
  if ($l) { return ($l.Substring($k.Length + 1)).Trim("'", '"') }
  return ''
}
function Mask($s) {
  $s = $s -replace '"(nimi|name|kirjasto|profiili|tili|tiedosto|kanava|sarja|laite|palvelin|osoitteelta|tallenne|kohde|vertainen|kayttaja|vanha|otsikko|title|user)":("([^"\\]|\\.)*"|[^,}]*)', '"$1":"<name>"'
  $s = $s -replace '((api[_-]?key|token|password|secret|sig|authorization)"?[=: ]+"?)[^ ",;&}]+', '$1***'
  $s = $s -replace '(bearer|basic) +[A-Za-z0-9._~+/=-]{8,}', '$1 ***'
  $s = $s -replace '(https?|wss?)://[^ "\\]+', '<url>'
  $s = $s -replace '/[^"]*\.(mkv|mp4|m4v|avi|ts|mov|webm|mp3|flac|m4a|ogg|opus|srt|ass|vtt|nfo|jpe?g|png)', '<file>'
  $s = $s -replace '[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}', '<email>'
  $s = $s -replace '[0-9a-f]{8}-?[0-9a-f]{4}-?[0-9a-f]{4}-?[0-9a-f]{4}-?[0-9a-f]{12}', '<id>'
  $s = $s -replace '(\d{1,3}\.){3}\d{1,3}', '<ip>'
  if ($s.Length -gt 600) { $s.Substring(0, 600) } else { $s }
}
Write-Output '# Deplex doctor report'
Write-Output ''
Write-Output '## Computer'
Write-Output "system: $([Environment]::OSVersion.VersionString)"
if (-not (Get-Command docker -ErrorAction SilentlyContinue)) { Write-Output 'docker: NOT INSTALLED'; return }
docker info *> $null
if ($LASTEXITCODE -ne 0) { Write-Output 'docker: NOT RUNNING'; return }
Write-Output "docker: $(docker version --format '{{.Server.Version}}' 2>$null), compose $(docker compose version --short 2>$null)"
Write-Output ''
Write-Output '## Installation'
if (-not (Test-Path -LiteralPath $EnvFile)) { Write-Output 'no .env in the folder (use -Dir FOLDER)' }
else {
  foreach ($k in 'DEPLEX_VERSION', 'DEPLEX_ACCESS', 'DEPLEX_BIND', 'DEPLEX_PORT', 'DEPLEX_PROXY', 'DEPLEX_INSTALL_METHOD', 'COMPOSE_FILE', 'DEPLEX_HWACCEL', 'DEPLEX_RADIO', 'DEPLEX_AI') {
    $v = Val $k; if ($v) { Write-Output "${k}: $v" }
  }
  foreach ($k in 'DEPLEX_HOST', 'DEPLEX_PUBLIC_URL', 'DEPLEX_PROXY_HOST', 'DEPLEX_HOME_NETWORKS', 'DEPLEX_LIVETV_TUNERS') { Write-Output "${k}: $(if (Val $k) { 'set' } else { 'not set' })" }
  $n = 1
  foreach ($k in 'DEPLEX_MEDIA_PATH', 'DEPLEX_MEDIA_PATH_2', 'DEPLEX_MEDIA_PATH_3', 'DEPLEX_MEDIA_PATH_4') {
    $v = Val $k; if (-not $v) { continue }
    if (Test-Path -LiteralPath $v -PathType Container) { Write-Output "media folder ${n}: ok, $(@(Get-ChildItem -LiteralPath $v -Directory -ErrorAction SilentlyContinue).Count) subfolders" }
    else { Write-Output "media folder ${n}: MISSING (is the disk or network share connected?)" }
    $n++
  }
  Write-Output "database backups made by the installer: $(@(Get-ChildItem -Path (Join-Path $Dir 'backups') -Filter 'deplex-db-*.dump' -ErrorAction SilentlyContinue).Count)"
  try { Write-Output "disk of the folder: $([math]::Floor((Get-Item -LiteralPath $Dir).PSDrive.Free / 1GB)) GB free" } catch {}
}
Write-Output ''
Write-Output '## Containers'
$ids = @(docker ps -aq --filter label=com.docker.compose.project=deplex 2>$null)
if ($ids.Count -eq 0) { Write-Output 'NONE' }
else {
  docker inspect -f '{{.Name}} | {{.Config.Image}} | {{.State.Status}}{{if .State.Health}} ({{.State.Health.Status}}){{end}} | restarts {{.RestartCount}} | exit {{.State.ExitCode}}{{if .State.OOMKilled}} | OUT OF MEMORY{{end}}' $ids |
    ForEach-Object { $_ -replace '^/', '' } | Sort-Object
}
Write-Output ''
Write-Output '## Web page'
$port = Val 'DEPLEX_PORT'; if (-not $port) { $port = '8080' }
try { Invoke-WebRequest -UseBasicParsing -TimeoutSec 8 -Uri "http://127.0.0.1:$port/healthz" | Out-Null; Write-Output "answers on port $port" }
catch { Write-Output "NO ANSWER on port $port (expected when Deplex is behind your own Traefik)" }
Write-Output ''
Write-Output '## Latest warnings and errors of Deplex (names, addresses and secrets hidden)'
$rows = @(docker logs --tail 3000 deplex 2>&1 | ForEach-Object { "$_" } | Where-Object { $_ -match '"level":"(WARN|ERROR)"|panicked|^Error' -and $_ -notmatch 'setup token' } | Select-Object -Last 25 | ForEach-Object { Mask $_ })
if ($rows.Count) { $rows | Write-Output } else { Write-Output 'none' }
Write-Output ''
Write-Output "Not included: Jellyfin's log, because it holds titles and user names. See it in Administration -> Status -> Log."
