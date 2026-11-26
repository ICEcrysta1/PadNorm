function Get-CheckedRuntimeAttributes([string]$Path) {
    try {
        $attributes = [IO.File]::GetAttributes($Path)
    } catch [IO.FileNotFoundException], [IO.DirectoryNotFoundException] {
        return
    }
    if ($attributes -band [IO.FileAttributes]::ReparsePoint) {
        throw ('Reparse point in build path: {0}' -f $Path)
    }
    $attributes
}

function Assert-RuntimePath([string]$Path, [switch]$Tree) {
    $full = [IO.Path]::GetFullPath($Path)
    for ($entry = $full; $entry; $entry = [IO.Path]::GetDirectoryName($entry)) {
        $null = Get-CheckedRuntimeAttributes $entry
    }
    if ($Tree -and [IO.Directory]::Exists($full)) {
        $directories = [Collections.Generic.Stack[string]]::new()
        $directories.Push($full)
        while ($directories.Count) {
            foreach ($entry in [IO.Directory]::EnumerateFileSystemEntries($directories.Pop())) {
                $attributes = Get-CheckedRuntimeAttributes $entry
                if ($attributes -band [IO.FileAttributes]::Directory) {
                    $directories.Push($entry)
                }
            }
        }
    }
}
