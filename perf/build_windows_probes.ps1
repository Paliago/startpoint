$ErrorActionPreference = 'Stop'
$revisions = [ordered]@{ base = '2e36d44'; library = '589654c'; games = 'a971945' }
foreach ($variant in $revisions.Keys) {
    $tree = Join-Path ([System.IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString())
    git worktree add --detach $tree $revisions[$variant]
    if ($LASTEXITCODE) { throw 'Worktree creation failed' }
    try {
        $examples = New-Item -ItemType Directory -Force "$tree/crates/core/examples"
        Copy-Item "$PSScriptRoot/windows_launcher.rs" $examples
        # Cargo's shared dependency cache avoids building dependencies three times.
        $target = Join-Path $PWD 'target/windows-probes'
        cargo build --locked --manifest-path "$tree/Cargo.toml" -p startpoint-core --example windows_launcher --target-dir $target
        if ($LASTEXITCODE) { throw 'Build failed' }
        Copy-Item "$target/debug/examples/windows_launcher.exe" "$variant.exe" -Force
    } finally {
        git worktree remove --force $tree
    }
}
