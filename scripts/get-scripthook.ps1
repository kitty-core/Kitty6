# Builds modpapi's ScriptHook VI (https://github.com/modpapi/scripthook-vi: the script hook and NativeDB the
# in-game trainer's player, vehicle, world, teleport and camera items call) and puts its shvi folder (core, plugins,
# natives) in a `shvi` folder beside the title's folder, where scripts\kitty6.ps1 loads it from (VICTORY_LOAD_DLLS).
# Its repository has no licence file and no releases, so Kitty6 does not ship the DLL: this builds your own.
# Needs git, CMake and Visual Studio 2022 (C++ workload).
#
#   .\scripts\get-scripthook.ps1            clone (or update) and build
param([string]$Into = '')
$repo = Split-Path $PSScriptRoot -Parent
$root = Split-Path $repo -Parent
if (-not $Into) { $Into = Join-Path $root 'shvi' }
$src = Join-Path $root 'shvi-src'
if (Test-Path (Join-Path $src '.git')) { git -C $src pull --ff-only } else { git clone --depth 1 https://github.com/modpapi/scripthook-vi $src }
if ($LASTEXITCODE) { Write-Host 'git failed'; return }
cmake -S $src -B (Join-Path $src 'build') -G 'Visual Studio 17 2022' -A x64
cmake --build (Join-Path $src 'build') --config Release -j 8
cmake --install (Join-Path $src 'build') --config Release --prefix (Join-Path $src 'dist')
$game = Join-Path $src 'dist\game\shvi'
if (-not (Test-Path (Join-Path $game 'shvi_core.dll'))) { Write-Host 'The build made no shvi_core.dll (see above).'; return }
New-Item -ItemType Directory -Force $Into | Out-Null
Copy-Item -Recurse -Force (Join-Path $game '*') $Into
# The full native table: the trainer's whole feature set (its README's advice).
$full = Join-Path $src 'nativedb\db\1794606036\native_table_full.json'
if (Test-Path $full) { Copy-Item -Force $full (Join-Path $Into 'natives\1794606036.json') }
Write-Host "ScriptHook VI: $Into (core, plugins, natives; kitty6.ps1 loads it at the next start)"
