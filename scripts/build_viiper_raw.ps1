# 在项目缓存中构建本项目的原始 HID 扩展，保留 third_party 内的官方发行包。
param([string]$OutputDirectory = (Join-Path $PSScriptRoot '..\target\viiper_raw'))

$ErrorActionPreference = 'Stop'
$repo = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$cache = Join-Path $repo '.tmp\viiper_raw'
$output = [IO.Path]::GetFullPath($OutputDirectory)
$commit = 'ef817d51ca1175c86c6c485c0bf52822c5d6ae49'
$patch = Join-Path $repo 'src\mapping\gamepad\outputs\dualsense\viiper\raw.patch'
New-Item -ItemType Directory -Path $cache, $output -Force | Out-Null
$library = Join-Path $output 'libVIIPER_raw.dll'
$stamp = Join-Path $output 'build.sha256'
$runtime = Join-Path $output 'runtime'
$resources = [ordered]@{
    'libVIIPER_raw.dll' = $library
    'licenses\VIIPER\LICENSE.txt' = Join-Path $repo 'third_party\viiper\LICENSE.txt'
    'licenses\VIIPER\raw.patch' = $patch
}

function Get-FileState([string[]]$Paths) {
    foreach ($path in $Paths) {
        $file = Get-Item -LiteralPath $path -Force
        "$($file.FullName)`t$($file.Length):$($file.LastWriteTimeUtc.ToFileTimeUtc()):$($file.CreationTimeUtc.ToFileTimeUtc())"
    }
}

# 构建脚本负责资源归属，Cargo 只同步这个纯运行目录，不扫描工具链和缓存。
function Publish-Runtime([string]$Signature) {
    $published = foreach ($relative in $resources.Keys) {
        $sourceFile = $resources[$relative]
        $targetFile = Join-Path $runtime $relative
        $ancestor = $targetFile
        while ($ancestor -and ($ancestor -eq $output -or $ancestor.StartsWith($output + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase))) {
            if ((Test-Path -LiteralPath $ancestor) -and ((Get-Item -LiteralPath $ancestor -Force).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
                throw "运行资源路径不能包含链接：$ancestor"
            }
            $ancestor = [IO.Path]::GetDirectoryName($ancestor)
        }
        if (-not (Test-Path -LiteralPath $targetFile) -or (Get-FileHash -LiteralPath $sourceFile -Algorithm SHA256).Hash -ne (Get-FileHash -LiteralPath $targetFile -Algorithm SHA256).Hash) {
            New-Item -ItemType Directory -Path (Split-Path -Parent $targetFile) -Force | Out-Null
            Copy-Item -LiteralPath $sourceFile -Destination $targetFile -Force
        }
        $targetFile
    }
    # 首行供脚本校验内容，文件状态与结束标记用于 Cargo 确认发布完整。
    $state = @($Signature, $output) + $inputState + @(Get-FileState (@($library) + $published)) + 'end'
    $contents = ($state -join "`n") + "`n"
    if ([IO.File]::ReadAllText($stamp) -cne $contents) {
        [IO.File]::WriteAllText($stamp, $contents, [Text.UTF8Encoding]::new($false))
    }
    Write-Output $runtime
}

function Get-VerifiedArchive($Name, $Url, $Sha256) {
    $archive = Join-Path $cache $Name
    if (-not (Test-Path -LiteralPath $archive)) {
        & curl.exe --fail --location --silent --show-error --retry 2 --output $archive $Url
        if ($LASTEXITCODE -ne 0) { throw "下载失败：$Url" }
    }
    if ((Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ne $Sha256) {
        throw "校验失败：$archive；请删除这个缓存文件后重试。"
    }
    return $archive
}

$compiler = (Get-Command x86_64-w64-mingw32-clang.exe -ErrorAction Stop).Source
$compilerBin = Split-Path -Parent $compiler
$buildInputs = @($PSCommandPath, $patch, $compiler)
$runtimeInputs = @($resources.Values | Where-Object { $_ -ne $library })
$inputState = @(Get-FileState (($buildInputs + $runtimeInputs) | Select-Object -Unique))
$buildSignature = (($buildInputs | ForEach-Object { (Get-FileHash -LiteralPath $_ -Algorithm SHA256).Hash }) -join ':')
if ((Test-Path -LiteralPath $library) -and (Test-Path -LiteralPath $stamp)) {
    $expected = $buildSignature + ':' + (Get-FileHash -LiteralPath $library -Algorithm SHA256).Hash
    if ((Get-Content -LiteralPath $stamp -TotalCount 1) -eq $expected) {
        Publish-Runtime $expected
        return
    }
}

$sourceArchive = Get-VerifiedArchive 'source.zip' "https://codeload.github.com/Alia5/VIIPER/zip/$commit" 'F028404F10698FABCD63195EA13B36DDA077CA5EC5A728B14433BDFEF991E43B'
$goArchive = Get-VerifiedArchive 'go1.27.2.windows-amd64.zip' 'https://dl.google.com/go/go1.27.2.windows-amd64.zip' '1314008898BD40DF77AF4B014F777F08873DBDFBCD3D92308728EE03304FE04F'
Add-Type -AssemblyName System.IO.Compression.FileSystem
$toolchains = Join-Path $cache 'toolchains'
$go = Join-Path $toolchains 'go\bin\go.exe'
if (-not (Test-Path -LiteralPath $go)) {
    [IO.Compression.ZipFile]::ExtractToDirectory($goArchive, $toolchains)
}

# 仅重建 target 下由本脚本生成的源码，不接触下载包和仓库源码。
$sourceParent = [IO.Path]::GetFullPath((Join-Path $output 'source'))
if (-not $sourceParent.StartsWith($output + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase)) {
    throw '生成源码路径越出构建目录。'
}
if (Test-Path -LiteralPath $sourceParent) {
    Remove-Item -LiteralPath $sourceParent -Recurse -Force
}
[IO.Compression.ZipFile]::ExtractToDirectory($sourceArchive, $sourceParent)
$source = Join-Path $sourceParent "VIIPER-$commit"

$environment = @{
    GOTOOLCHAIN = 'local'
    GOOS = 'windows'
    GOARCH = 'amd64'
    CGO_ENABLED = '1'
    CC = '"' + $compiler + '"'
    GOPATH = Join-Path $cache 'gopath'
    GOCACHE = Join-Path $output 'gocache'
    GOTMPDIR = Join-Path $output 'temp'
    TEMP = Join-Path $output 'temp'
    TMP = Join-Path $output 'temp'
    PATH = $compilerBin + ';' + $env:PATH
}
$previous = @{}
foreach ($name in $environment.Keys) {
    $previous[$name] = [Environment]::GetEnvironmentVariable($name, 'Process')
    [Environment]::SetEnvironmentVariable($name, $environment[$name], 'Process')
}
New-Item -ItemType Directory -Path $env:GOTMPDIR -Force | Out-Null
Push-Location -LiteralPath $source
try {
    & git.exe apply --check $patch
    if ($LASTEXITCODE -ne 0) { throw '源码补丁预检失败。' }
    & git.exe apply $patch
    if ($LASTEXITCODE -ne 0) { throw '源码补丁应用失败。' }
    & $go test -mod=readonly ./device/dualsense ./internal/server/usb -run 'TestRaw|TestBuildConfigDescriptor' -count=1 -timeout=30s
    if ($LASTEXITCODE -ne 0) { throw '原始 HID 回归验证失败。' }
    & $go build -mod=readonly -trimpath '-ldflags=-buildid=' -buildmode=c-shared -o $library ./lib/viiper
    if ($LASTEXITCODE -ne 0) { throw '原始 HID DLL 构建失败。' }
    $signature = $buildSignature + ':' + (Get-FileHash -LiteralPath $library -Algorithm SHA256).Hash
    [IO.File]::WriteAllText($stamp, "$signature`n", [Text.UTF8Encoding]::new($false))
    Publish-Runtime $signature
} finally {
    Pop-Location
    foreach ($name in $previous.Keys) {
        [Environment]::SetEnvironmentVariable($name, $previous[$name], 'Process')
    }
}
