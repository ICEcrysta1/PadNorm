param([Parameter(Mandatory = $true)][string]$OutputDirectory)

$ErrorActionPreference = 'Stop'
$OutputDirectory = [IO.Path]::GetFullPath($OutputDirectory)
$version = '3.4.20'
$asset = "SDL3-$version-win32-x64.zip"
$checksum = '368BED8B24E44AD9EA372990814F2343FCFB9E468ABB7F8F4A3BC146C7304752'
$archive = Join-Path $OutputDirectory $asset
$files = 'SDL3.dll', 'LICENSE.txt'
foreach ($name in @($asset) + $files) {
    for ($entry = (Join-Path $OutputDirectory $name); $entry; $entry = [IO.Path]::GetDirectoryName($entry)) {
        try {
            $attributes = [IO.File]::GetAttributes($entry)
        } catch [IO.FileNotFoundException], [IO.DirectoryNotFoundException] {
            continue
        }
        if ($attributes -band [IO.FileAttributes]::ReparsePoint) {
            throw "SDL 构建路径包含重解析点：$entry"
        }
    }
}
New-Item -ItemType Directory -Path $OutputDirectory -Force | Out-Null

if (-not (Test-Path -LiteralPath $archive -PathType Leaf) -or
    (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ne $checksum) {
    $download = "$archive.$([Guid]::NewGuid().ToString('N')).part"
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
    foreach ($name in $files) {
        $entry = $zip.GetEntry($name)
        if ($null -eq $entry) { throw "SDL $version 归档缺少 $name" }
        $target = Join-Path $OutputDirectory $name
        $candidate = "$target.$([Guid]::NewGuid().ToString('N')).part"
        try {
            [System.IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $candidate, $false)
            if (-not [IO.File]::Exists($target) -or
                (Get-FileHash -LiteralPath $target).Hash -ne (Get-FileHash -LiteralPath $candidate).Hash) {
                Move-Item -LiteralPath $candidate -Destination $target -Force
            }
        } finally {
            [IO.File]::Delete($candidate)
        }
    }
} finally {
    $zip.Dispose()
}
