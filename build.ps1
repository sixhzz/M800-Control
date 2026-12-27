# Compila o programa, cria a pasta "M800 Control" e o M800-Control.zip.
# Os temporarios ficam em um caminho curto, porque o vinculador do Visual Studio falha em caminhos muito longos.
$ErrorActionPreference = 'Stop'
if (-not $env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR = "$env:TEMP\m800-control" }
# Sem depender do Visual C++ instalado e sem gravar a pasta do usuario dentro do programa.
$env:CARGO_ENCODED_RUSTFLAGS = @('-C', 'target-feature=+crt-static', "--remap-path-prefix=$env:USERPROFILE=~") -join [char]31
cargo build --release --locked --manifest-path "$PSScriptRoot\Cargo.toml"
if ($LASTEXITCODE) { exit 1 }
$out = "$PSScriptRoot\M800 Control"; New-Item -ItemType Directory -Force $out | Out-Null
Copy-Item "$env:CARGO_TARGET_DIR\release\m800-control.exe" "$out\M800 Control.exe" -Force
Copy-Item "$PSScriptRoot\LICENCAS*.txt" $out -Force
# So o programa e as licencas: a pasta "dados" de quem compila nunca entra no zip.
Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
$zip = "$PSScriptRoot\M800-Control.zip"; if (Test-Path $zip) { [IO.File]::Delete($zip) }
$z = [IO.Compression.ZipFile]::Open($zip, 'Create')
try { Get-ChildItem $out -File | Where-Object { $_.Name -eq 'M800 Control.exe' -or $_.Name -like 'LICENCAS*.txt' } | ForEach-Object { [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($z, $_.FullName, "M800 Control/$($_.Name)") } } finally { $z.Dispose() }
"Pronto: $out"