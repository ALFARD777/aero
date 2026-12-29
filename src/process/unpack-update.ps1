$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression.FileSystem
$exe = Join-Path (Get-Location) 'aero.exe'
$zip = [IO.Compression.ZipFile]::OpenRead((Join-Path (Get-Location) 'release.zip'))
try {
    $entry = $zip.GetEntry('aero.exe')
    if (!$entry -or $entry.Length -le 0 -or $entry.Length -gt 256MB) {
        throw 'Invalid aero.exe entry in release.zip'
    }
    [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $exe)
} finally {
    $zip.Dispose()
}
$info = [Diagnostics.FileVersionInfo]::GetVersionInfo($exe)
if ($info.ProductName -ine 'aero' -or $info.ProductVersion -cne $version) {
    throw 'Unexpected Aero product or version'
}
