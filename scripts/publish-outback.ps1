param(
    [ValidatePattern('^[0-9]+\.[0-9]+\.[0-9]+$')]
    [string]$Version,
    [ValidateSet('panel','node','both')]
    [string]$Component = 'both',
    [switch]$Preview
)

$ErrorActionPreference = 'Stop'
$repository = 'https://github.com/sootypage/outbackserver-hosting-panel.git'
$source = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
function Invoke-Git {
    & git @args
    if ($LASTEXITCODE -ne 0) { throw "Git command failed with exit code $LASTEXITCODE. See the Git output above." }
}
$null = Get-Command git -ErrorAction Stop
$publisherRoot = [IO.Path]::GetTempPath()
$staging = Join-Path $publisherRoot ('outback-publish-' + [Guid]::NewGuid().ToString('N'))
try {
    Write-Host 'Connecting to GitHub...'
    Invoke-Git clone --no-tags -- $repository $staging
    & git -C $staging show-ref --verify --quiet refs/heads/main
    if ($LASTEXITCODE -eq 0) {
        Invoke-Git -C $staging switch main
    } else {
        & git -C $staging show-ref --verify --quiet refs/remotes/origin/main
        if ($LASTEXITCODE -eq 0) {
            Invoke-Git -C $staging switch --track origin/main
        } else {
            Invoke-Git -C $staging switch -c main
        }
    }

    $folders = @('api-clients','backend','backend-extensions','bins','database','database-migrator','deploy',
        'docker','embedded-assets','frontend','rule-validator','rule-validator-wasm','schema-extension',
        'scripts','shared','.sqlx','.extension-templates','.hooks','README-assets')
    # Only the source folders above are copied. Keep source directories named logs or data.
    $excludedDirs = @('.git','node_modules','.pnpm-store','target','dist','.vite','.cache','.turbo',
        (Join-Path $source 'database/lib'))
    $excludedFiles = @('.env','.env.*','*.env','*.local','*.pem','*.key','*.p12','*.pfx','*.log',
        '*.secrets.*','credentials.json','secrets.json')
    Write-Host 'Preparing source files for upload...'
    foreach ($folder in $folders) {
        $folderSource = Join-Path $source $folder
        if (!(Test-Path -LiteralPath $folderSource -PathType Container)) { continue }
        Write-Host "  Copying $folder"
        $folderDestination = Join-Path $staging $folder
        & robocopy $folderSource $folderDestination /E /XJ /R:1 /W:1 /NFL /NDL /NJH /NJS /NP /XD @excludedDirs /XF @excludedFiles
        if ($LASTEXITCODE -ge 8) { throw "Could not copy source folder $folder." }
    }
    $rootFiles = @('Cargo.toml','Cargo.lock','Cross.toml','README.md','DEVELOPMENT.md','SECURITY.md','CONTRIBUTING.md',
        'LICENSE','LICENSE.md','LICENSE.txt','NOTICE','NOTICE.md','.env.example','.gitignore','.dockerignore',
        '.gitattributes','installer.sh','start.sh','start.bat','compose.yml','compose.aio.yml',
        'compose.shop.yml','compose.minimal.yml','compose.heavy.yml','compose.heavy.aio.yml',
        'compose.with-db-backups.yml')
    foreach ($file in $rootFiles) {
        $fileSource = Join-Path $source $file
        if (Test-Path -LiteralPath $fileSource -PathType Leaf) {
            Copy-Item -LiteralPath $fileSource -Destination (Join-Path $staging $file) -Force
        }
    }
    $workflowFolder = Join-Path $staging '.github/workflows'
    $null = New-Item -ItemType Directory -Path $workflowFolder -Force
    Copy-Item -LiteralPath (Join-Path $source '.github/workflows/outback-release.yml') -Destination $workflowFolder -Force

    Write-Host 'Staging files with Git...'
    Invoke-Git -C $staging -c core.autocrlf=false add --all
    Invoke-Git -C $staging ls-files --error-unmatch -- 'frontend/src/pages/admin/nodes/logs/AdminNodeLogs.tsx' `
        'frontend/src/pages/admin/servers/logs/AdminServerLogs.tsx' 'frontend/src/api/server/logs/getCrashes.ts' `
        'backend/src/routes/api/client/servers/_server_/logs/mod.rs' | Out-Null
    Invoke-Git -C $staging update-index --chmod=+x installer.sh start.sh scripts/outback-update-runner.sh scripts/outback-update-host.sh scripts/setup-outback-updates.sh
    Invoke-Git -C $staging --no-pager diff --cached --stat --stat-count=30
    if ($Preview) { Write-Host 'Preview finished. Nothing was pushed.'; return }
    $answer = Read-Host "Publish the staged files to $repository (type YES to continue)"
    if ($answer -cne 'YES') { Write-Host 'Publishing cancelled.'; return }

    $versionPrompt = 'Version for a downloadable release (Enter to publish source only)'
    $requestedVersion = $Version
    if (-not $requestedVersion) { $requestedVersion = Read-Host $versionPrompt }
    $tagPrefixes = @()
    if ($Component -in @('panel','both')) { $tagPrefixes += 'panel' }
    if ($Component -in @('node','both')) { $tagPrefixes += 'wings' }
    $releaseRefs = @()
    while ($requestedVersion) {
        if ($requestedVersion -match '^[0-9]+\.[0-9]+\.[0-9]+$') {
            $releaseRefs = @($tagPrefixes | ForEach-Object { "refs/tags/$_-v$requestedVersion" })
            $remoteTags = @(Invoke-Git -C $staging ls-remote --refs --tags origin @releaseRefs)
            if ($remoteTags.Count -eq 0) { break }
            $existingTags = $remoteTags | ForEach-Object { ($_ -split "`t", 2)[1] -replace '^refs/tags/', '' }
            Write-Warning "These release tags already exist: $($existingTags -join ', '). Choose a new version or press Enter to publish source only."
        } else {
            Write-Warning 'Enter a version such as 1.4.1.'
        }
        $releaseRefs = @()
        $requestedVersion = Read-Host $versionPrompt
    }

    & git -C $staging diff --cached --quiet
    if ($LASTEXITCODE -eq 1) {
        Write-Host 'Creating the source commit...'
        Invoke-Git -C $staging commit --quiet -m 'Publish OutbackServer Hosting source'
    } elseif ($LASTEXITCODE -ne 0) {
        throw 'Could not inspect staged changes.'
    }
    $refs = @('HEAD:refs/heads/main')
    foreach ($releaseRef in $releaseRefs) {
        $refs += "HEAD:$releaseRef"
    }
    Write-Host 'Uploading the main branch and any release tags...'
    Invoke-Git -C $staging push --atomic origin @refs
    Write-Host 'Source uploaded.'
    if ($releaseRefs.Count -gt 0) {
        Write-Host 'GitHub Actions will build the release images and attach the installer.'
    }
} finally {
    $resolvedStaging = [IO.Path]::GetFullPath($staging)
    $resolvedParent = [IO.Path]::GetFullPath($publisherRoot).TrimEnd('\','/')
    if ((Split-Path -Parent $resolvedStaging) -eq $resolvedParent -and
        (Split-Path -Leaf $resolvedStaging) -match '^outback-publish-[0-9a-f]{32}$' -and
        (Test-Path -LiteralPath $resolvedStaging -PathType Container)) {
        Remove-Item -LiteralPath $resolvedStaging -Recurse -Force
    }
}
