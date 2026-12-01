# 在项目缓存中构建带 USB/IP 修正的 VIIPER，保留 third_party 内的官方发行包。
param([string]$OutputDirectory = (Join-Path $PSScriptRoot '..\..\..\target\viiper_raw'))

$ErrorActionPreference = 'Stop'
$repo = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\..\..'))
$cache = Join-Path $repo '.tmp\viiper_raw'
$output = [IO.Path]::GetFullPath($OutputDirectory)
$commit = 'ef817d51ca1175c86c6c485c0bf52822c5d6ae49'
$patch = Join-Path $PSScriptRoot '..\patch\raw.patch'
$library = Join-Path $output 'libVIIPER_raw.dll'
$header = Join-Path $output 'libVIIPER_raw.h'
$stamp = Join-Path $output 'build.sha256'
$toolchains = Join-Path $cache 'toolchains'
$go = Join-Path $toolchains 'go\bin\go.exe'

foreach ($path in @($library, $header, $stamp, $go, (Join-Path $cache 'source.zip'),
        (Join-Path $cache 'go1.27.2.windows-amd64.zip'), (Join-Path $cache 'gopath'),
        (Join-Path $output 'gocache'))) {
    for ($entry = $path; $entry; $entry = [IO.Path]::GetDirectoryName($entry)) {
        try {
            $attributes = [IO.File]::GetAttributes($entry)
        } catch [IO.FileNotFoundException], [IO.DirectoryNotFoundException] {
            continue
        }
        if ($attributes -band [IO.FileAttributes]::ReparsePoint) {
            throw "VIIPER 构建路径包含重解析点：$entry"
        }
    }
}
New-Item -ItemType Directory -Path $cache, $output -Force | Out-Null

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
function Get-BuildSignature {
    (@($PSCommandPath, $patch, $compiler, $library, $header) | ForEach-Object {
        (Get-FileHash -LiteralPath $_ -Algorithm SHA256).Hash
    }) -join ':'
}

# 两个平台均由组件脚本校验自己的缓存。Windows 共享 Go 工具链需串行安装。
$mutex = [Threading.Mutex]::new($false, 'Local\PadNorm.VIIPER.Build')
try {
    try { $null = $mutex.WaitOne() } catch [Threading.AbandonedMutexException] {}
    if ((Test-Path -LiteralPath $library -PathType Leaf) -and
        (Test-Path -LiteralPath $header -PathType Leaf) -and
        (Test-Path -LiteralPath $stamp -PathType Leaf)) {
        $expected = Get-BuildSignature
        if ((Get-Content -LiteralPath $stamp -TotalCount 1) -ceq $expected) {
            Write-Output $library
            return
        }
    }

    $sourceArchive = Get-VerifiedArchive 'source.zip' "https://codeload.github.com/Alia5/VIIPER/zip/$commit" 'F028404F10698FABCD63195EA13B36DDA077CA5EC5A728B14433BDFEF991E43B'
    $goArchive = Get-VerifiedArchive 'go1.27.2.windows-amd64.zip' 'https://dl.google.com/go/go1.27.2.windows-amd64.zip' '1314008898BD40DF77AF4B014F777F08873DBDFBCD3D92308728EE03304FE04F'
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    if (-not (Test-Path -LiteralPath $go)) {
        [IO.Compression.ZipFile]::ExtractToDirectory($goArchive, $toolchains)
    }
    $work = Join-Path $output ('.build-' + [Guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Path $work | Out-Null
    try {
        [IO.Compression.ZipFile]::ExtractToDirectory($sourceArchive, (Join-Path $work 'source'))
        $source = Join-Path $work "source\VIIPER-$commit"
        $environment = @{
            GIT_CEILING_DIRECTORIES = $work
            GOTOOLCHAIN = 'local'
            GOOS = 'windows'
            GOARCH = 'amd64'
            CGO_ENABLED = '1'
            CC = '"' + $compiler + '"'
            GOPATH = Join-Path $cache 'gopath'
            GOCACHE = Join-Path $output 'gocache'
            GOTMPDIR = Join-Path $work 'temp'
            TEMP = Join-Path $work 'temp'
            TMP = Join-Path $work 'temp'
            PATH = $compilerBin + ';' + $env:PATH
        }
        $previous = @{}
        foreach ($name in $environment.Keys) {
            $previous[$name] = [Environment]::GetEnvironmentVariable($name, 'Process')
            [Environment]::SetEnvironmentVariable($name, $environment[$name], 'Process')
        }
        New-Item -ItemType Directory -Path $env:GOTMPDIR | Out-Null
        Push-Location -LiteralPath $source
        try {
            & git.exe apply $patch
            if ($LASTEXITCODE -ne 0) { throw '源码补丁应用失败。' }
            & $go test -mod=readonly ./device/dualsense ./internal/server/usb -count=1 -timeout=30s
            if ($LASTEXITCODE -ne 0) { throw 'VIIPER 回归验证失败。' }
            & $go build -mod=readonly -trimpath '-ldflags=-buildid=' -buildmode=c-shared -o (Join-Path $work 'libVIIPER_raw.dll') ./lib/viiper
            if ($LASTEXITCODE -ne 0) { throw 'VIIPER DLL 构建失败。' }
        } finally {
            Pop-Location
            foreach ($name in $previous.Keys) {
                [Environment]::SetEnvironmentVariable($name, $previous[$name], 'Process')
            }
        }
        Move-Item -LiteralPath (Join-Path $work 'libVIIPER_raw.h') -Destination $header -Force
        Move-Item -LiteralPath (Join-Path $work 'libVIIPER_raw.dll') -Destination $library -Force
        [IO.File]::WriteAllText($stamp, "$(Get-BuildSignature)`n", [Text.UTF8Encoding]::new($false))
        Write-Output $library
    } finally {
        # 仅清理本次生成的独立临时目录。
        if ([IO.Path]::GetDirectoryName([IO.Path]::GetFullPath($work)) -eq $output) {
            Remove-Item -LiteralPath $work -Recurse -Force
        }
    }
} finally {
    $mutex.ReleaseMutex()
    $mutex.Dispose()
}
