param([Parameter(Mandatory = $true)][string]$OutputDirectory)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot '..\..\scripts\runtime_paths.ps1')
Assert-RuntimePath $OutputDirectory -Tree
$version = '3.4.20'
$asset = "SDL3-$version-win32-x64.zip"
$checksum = '368BED8B24E44AD9EA372990814F2343FCFB9E468ABB7F8F4A3BC146C7304752'
$archive = Join-Path $OutputDirectory $asset
New-Item -ItemType Directory -Path $OutputDirectory -Force | Out-Null

if (-not (Test-Path -LiteralPath $archive -PathType Leaf) -or
    (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ne $checksum) {
    $download = "$archive.part"
    try {
        Invoke-WebRequest -UseBasicParsing -Uri "https://github.com/libsdl-org/SDL/releases/download/release-$version/$asset" -OutFile $download
        if ((Get-FileHash -LiteralPath $download -Algorithm SHA256).Hash -ne $checksum) {
            throw "SDL $version 归档校验失败"
        }
        Move-Item -LiteralPath $download -Destination $archive -Force
    } finally {
        if (Test-Path -LiteralPath $download) {
            Remove-Item -LiteralPath $download
        }
    }
}

Add-Type -AssemblyName System.IO.Compression.FileSystem
$zip = [System.IO.Compression.ZipFile]::OpenRead($archive)
try {
    foreach ($name in 'SDL3.dll', 'LICENSE.txt') {
        $entry = $zip.GetEntry($name)
        if ($null -eq $entry) { throw "SDL $version 归档缺少 $name" }
        $target = Join-Path $OutputDirectory $name
        [System.IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $target, $true)
        # 使下游同步能够识别重新提取，即使新归档保留了条目时间。
        [IO.File]::SetLastWriteTimeUtc($target, [DateTime]::UtcNow)
    }
} finally {
    $zip.Dispose()
}
