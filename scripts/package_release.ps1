param(
    [Parameter(Mandatory = $true)][string]$ArtifactDirectory,
    [Parameter(Mandatory = $true)][string]$OutputDirectory
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'runtime_paths.ps1')

$artifacts = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($ArtifactDirectory)
$output = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDirectory)
if ((Join-Path $artifacts 'padnorm.exe') -eq (Join-Path $output 'padnorm.exe')) {
    throw '发行目录必须与 Cargo 产物目录分开。'
}

$manifest = 'padnorm.runtime-files'
$manifestPath = Join-Path $artifacts $manifest
Assert-RuntimePath $manifestPath
$resources = @('padnorm.exe') + @([IO.File]::ReadAllLines($manifestPath, [Text.Encoding]::UTF8)) + @($manifest)

# 先验证完整清单与两端路径，再复制程序、资源和清单。
$files = foreach ($relative in $resources) {
    if ($relative -match '[:\\\x00-\x1f]|(^|/)([^/]*[. ]|)(/|$)|^config(/|$)') {
        throw "无效的运行资源路径：$relative"
    }
    $source = Join-Path $artifacts $relative
    $destination = Join-Path $output $relative
    Assert-RuntimePath $source
    Assert-RuntimePath $destination
    if (-not [IO.File]::Exists($source)) {
        throw "缺少构建产物：$source"
    }
    [PSCustomObject]@{ Source = $source; Destination = $destination }
}

foreach ($file in $files) {
    [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($file.Destination)) | Out-Null
    [IO.File]::Copy($file.Source, $file.Destination, $true)
}
Write-Output $output
