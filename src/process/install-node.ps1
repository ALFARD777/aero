$ErrorActionPreference = 'Stop'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

$arch = switch ($env:PROCESSOR_ARCHITECTURE) {
    'ARM64' { 'arm64' }
    'AMD64' { 'x64' }
    default { throw "Unsupported Node.js architecture: $env:PROCESSOR_ARCHITECTURE" }
}
$base = 'https://nodejs.org/dist/latest-v24.x'
$manifest = Invoke-RestMethod -UseBasicParsing -Uri "$base/SHASUMS256.txt" -TimeoutSec 30
$entry = [regex]::Match($manifest, "(?m)^([a-f0-9]{64})[ `t]+(node-v24\.\d+\.\d+-win-$arch\.zip)\r?$")
if (-not $entry.Success) { throw 'Node.js download not found in SHASUMS256.txt' }
$file = $entry.Groups[2].Value
$archive = Join-Path (Get-Location) $file
$versionedBase = 'https://nodejs.org/dist/' + ($file -split '-')[1]
Invoke-WebRequest -UseBasicParsing -Uri "$versionedBase/$file" -OutFile $archive -TimeoutSec 180
if ((Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ne $entry.Groups[1].Value) {
    throw 'Node.js archive checksum mismatch'
}
& "$env:SystemRoot\System32\tar.exe" -xf $archive
if ($LASTEXITCODE -ne 0) { throw "Could not unpack Node.js: tar exited with $LASTEXITCODE" }
Rename-Item -LiteralPath ([IO.Path]::GetFileNameWithoutExtension($file)) -NewName 'node'
