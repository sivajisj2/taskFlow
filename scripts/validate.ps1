[CmdletBinding()]
param(
    [string]$ApiBaseUrl = 'http://127.0.0.1:8080',
    [string]$PsqlPath,
    [string]$DatabaseUrl,
    [string]$ComposeDatabase = 'taskflow_validation',
    [string]$ResponsePath
)

$ErrorActionPreference = 'Stop'
$ApiBaseUrl = $ApiBaseUrl.TrimEnd('/')
if ([bool]$PsqlPath -ne [bool]$DatabaseUrl) {
    throw 'Supply both -PsqlPath and -DatabaseUrl to use a PostgreSQL instance outside Docker Compose.'
}

function Invoke-TaskFlow {
    param(
        [string]$Method,
        [string]$Path,
        [int]$Expect = 200,
        [string]$Token,
        [object]$Body,
        [switch]$Raw
    )

    $request = @{
        Uri = "$ApiBaseUrl$Path"
        Method = $Method
        UseBasicParsing = $true
        TimeoutSec = 15
    }
    if ($Token) { $request.Headers = @{ Authorization = "Bearer $Token" } }
    if ($null -ne $Body) {
        $request.ContentType = 'application/json'
        $request.Body = ConvertTo-Json -InputObject $Body -Depth 10 -Compress
    }
    try {
        $response = Invoke-WebRequest @request
    } catch {
        $errorResponse = $_.Exception.Response
        if ($null -eq $errorResponse -or [int]$errorResponse.StatusCode -ne $Expect) { throw }
        return
    }
    if ([int]$response.StatusCode -ne $Expect) {
        throw "$Method $Path returned $($response.StatusCode), expected $Expect."
    }
    if ($Raw) {
        [string]$response.Content
    } elseif ($response.Content) {
        ConvertFrom-Json -InputObject ([string]$response.Content)
    }
}

function Assert-Result {
    param([bool]$Condition, [string]$Message)
    if (!$Condition) { throw $Message }
}

function SignIn-TaskFlow {
    param([string]$Email, [string]$Password)
    $login = Invoke-TaskFlow POST /auth/login -Body @{ email = $Email; password = $Password }
    Assert-Result (-not ($login.PSObject.Properties.Name -contains 'access_token')) 'Login returned a JWT before 2FA.'
    Assert-Result (-not ($login.PSObject.Properties.Name -contains 'code')) 'Login returned an OTP directly.'
    Assert-Result ($login.expires_in -eq 300) 'Unexpected OTP lifetime.'
    $challenge = [guid]$login.login_challenge_id
    $delivery = Invoke-TaskFlow GET "/dev/email-logs/latest?challenge_id=$challenge"
    Assert-Result ($delivery.code -cmatch '^[0-9]{6}$') 'The email did not contain a six-digit code.'
    $session = Invoke-TaskFlow POST /auth/verify-2fa -Body @{
        login_challenge_id = $challenge
        code = $delivery.code
    }
    Assert-Result ($session.token_type -eq 'Bearer' -and $session.access_token -match '^[^.]+\.[^.]+\.[^.]+$') '2FA did not return a JWT.'
    $session
}

function Assert-TaskView {
    param([object]$View, [int]$Count, [bool]$Hit)
    Assert-Result (@($View.tasks).Count -eq $Count) "Expected $Count assigned tasks."
    Assert-Result ($View.cache.hit -is [bool] -and $View.cache.hit -eq $Hit) "Expected cache.hit=$Hit."
}

$health = Invoke-TaskFlow GET /health
Assert-Result ($health.database -eq 'connected') 'Health did not report a database connection.'
$seed = Invoke-TaskFlow POST /seed/users
$reseed = Invoke-TaskFlow POST /seed/users
Assert-Result (@($seed.users).Count -eq 2 -and
    ($seed.users.id -join ',') -eq ($reseed.users.id -join ',')) 'Seeding was not idempotent.'
$admin = SignIn-TaskFlow admin@example.com 'Admin@123'
Assert-Result ($admin.user.role -eq 'admin') 'Expected the admin role.'
$adminToken = $admin.access_token
$jamesId = [guid]($seed.users | Where-Object { $_.email -eq 'jamesbond@example.com' }).id
Assert-Result (@((Invoke-TaskFlow GET /tasks -Token $adminToken).tasks).Count -eq 0) 'Use a fresh validation database with zero tasks.'

# This fixture lets the HTTP checks prove that both the old and new owners lose their cached lists.
# Only insert when the SQL connection points to the same freshly seeded database.
$otherId = [guid]::NewGuid()
$otherEmail = "validation-$($otherId.ToString('N'))@example.com"
$fixtureSql = @"
INSERT INTO users (id, full_name, email, hashed_password, role)
SELECT '$otherId', 'Validation Staff', '$otherEmail', hashed_password, 'staff'
FROM users WHERE id = '$jamesId' AND email = 'jamesbond@example.com'
RETURNING id;
"@
if ($PsqlPath) {
    $fixture = $fixtureSql | & $PsqlPath --no-psqlrc --quiet --tuples-only --no-align --set=ON_ERROR_STOP=1 --dbname $DatabaseUrl
    $fixtureExit = $LASTEXITCODE
} else {
    $composeFile = Join-Path (Split-Path -Parent $PSScriptRoot) 'docker-compose.yml'
    $fixture = $fixtureSql | docker compose -f $composeFile exec -T postgres psql --no-psqlrc --quiet --tuples-only --no-align --set=ON_ERROR_STOP=1 -U taskflow -d $ComposeDatabase
    $fixtureExit = $LASTEXITCODE
}
Assert-Result ($fixtureExit -eq 0 -and "$fixture".Trim() -eq $otherId.ToString()) 'Could not add a second staff user to the isolated validation database.'

$titles = @(
    'Review the briefing',
    'Confirm the handoff',
    'Check the audit trail',
    'Draft the weekly summary',
    'Archive completed reports'
)
$ids = @(
    foreach ($title in $titles) {
        $task = Invoke-TaskFlow POST /tasks -Expect 201 -Token $adminToken -Body @{
            title = $title
            description = 'Created by the PowerShell assessment workflow.'
        }
        $task.id
    }
)
Assert-Result (@((Invoke-TaskFlow GET /tasks -Token $adminToken).tasks).Count -eq 5) 'Expected exactly five tasks.'
$assignment = @{ task_ids = $ids[0..2]; assigned_to_id = $jamesId }
$assigned = Invoke-TaskFlow POST /tasks/assign -Token $adminToken -Body $assignment
Assert-Result (@($assigned.tasks).Count -eq 3) 'Expected exactly three assigned tasks.'

$james = SignIn-TaskFlow jamesbond@example.com 'James@123'
Assert-Result ($james.user.role -eq 'staff') 'Expected the staff role.'
$jamesToken = $james.access_token
Invoke-TaskFlow GET /tasks/view-my-tasks -Expect 401
Invoke-TaskFlow POST /tasks -Token $jamesToken -Expect 403 -Body @{ title = 'Forbidden request' }
Invoke-TaskFlow POST /tasks/assign -Token $jamesToken -Expect 403 -Body $assignment
Invoke-TaskFlow GET /tasks -Token $jamesToken -Expect 403
Invoke-TaskFlow POST /tasks/assign -Token $adminToken -Expect 404 -Body @{
    task_ids = @($ids[3], [guid]::NewGuid())
    assigned_to_id = $jamesId
}

$first = Invoke-TaskFlow GET /tasks/view-my-tasks -Token $jamesToken
Assert-TaskView $first 3 $false
Assert-Result (($first.tasks.id -join ',') -eq ($assigned.tasks.id -join ',')) 'James saw tasks outside his assignment.'
$second = Invoke-TaskFlow GET /tasks/view-my-tasks -Token $jamesToken
Assert-TaskView $second 3 $true
Write-Host 'PASS - five tasks, three assigned, staff receives 403, James sees MISS then HIT.'

$other = SignIn-TaskFlow $otherEmail 'James@123'
$otherToken = $other.access_token
Assert-TaskView (Invoke-TaskFlow GET /tasks/view-my-tasks -Token $otherToken) 0 $false
Assert-TaskView (Invoke-TaskFlow GET /tasks/view-my-tasks -Token $otherToken) 0 $true
$null = Invoke-TaskFlow POST /tasks/assign -Token $adminToken -Body @{
    task_ids = @($ids[0])
    assigned_to_id = $otherId
}
Assert-TaskView (Invoke-TaskFlow GET /tasks/view-my-tasks -Token $jamesToken) 2 $false
$moved = Invoke-TaskFlow GET /tasks/view-my-tasks -Token $otherToken
Assert-TaskView $moved 1 $false
Assert-Result ($moved.tasks[0].id -eq $ids[0]) 'Reassignment returned the wrong task to the new owner.'

$null = Invoke-TaskFlow POST /tasks/assign -Token $adminToken -Body @{
    task_ids = @($ids[0])
    assigned_to_id = $jamesId
}
Assert-TaskView (Invoke-TaskFlow GET /tasks/view-my-tasks -Token $otherToken) 0 $false
Assert-TaskView (Invoke-TaskFlow GET /tasks/view-my-tasks -Token $jamesToken) 3 $false
$responseJson = Invoke-TaskFlow GET /tasks/view-my-tasks -Token $jamesToken -Raw
$final = ConvertFrom-Json -InputObject $responseJson
Assert-TaskView $final 3 $true
Assert-Result (@((Invoke-TaskFlow GET /tasks -Token $adminToken).tasks).Count -eq 5) 'The database no longer contains exactly five tasks.'
Write-Host 'PASS - reassignment invalidated both owners, caches stayed isolated, and James again has three tasks.'

if ($ResponsePath) { Set-Content -LiteralPath $ResponsePath -Value $responseJson -Encoding utf8 }
$responseJson
