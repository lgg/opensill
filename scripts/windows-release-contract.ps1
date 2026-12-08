# The version and explicit request must agree before any release work.
function Get-OpenSillReleaseTag([string]$Version, [bool]$BundleActive, [string]$Request, [string]$Event, [string]$Message) {
    if ($Version -cnotmatch '^(0|[1-9][0-9]{0,3})\.(0|[1-9][0-9]{0,3})\.(0|[1-9][0-9]{0,3})\z' -or $BundleActive) {
        throw 'Invalid portable release configuration.'
    }
    $tag = 'v' + $Version
    if ($Request.Trim() -cne $tag) { throw 'Release request does not match the application version.' }
    if ($Event -ceq 'push') {
        if ($Message.TrimEnd([char[]]@([char]13,[char]10)) -cne ('release: publish portable ' + $tag)) { throw 'Unexpected release commit message.' }
    } elseif ($Event -cne 'workflow_dispatch') { throw 'Unsupported release event.' }
    return $tag
}
