set -euo pipefail

pattern='^(feat|fix|perf|refactor|docs|test|build|ci|chore|revert)(\([^()[:space:]]+\))?!?: [^[:space:]].*$'
if [[ ${1:-} == --title ]]; then
    if [[ ! ${PR_TITLE:?} =~ $pattern ]]; then
        echo 'PR title must follow Conventional Commits' >&2
        exit 1
    fi
    exit 0
fi

subjects=$(git log --no-merges --format='%h %s' "${BASE_SHA:?}..${HEAD_SHA:?}")
result=0
while read -r sha subject; do
    if [[ -n $sha && ! $subject =~ $pattern ]]; then
        printf 'Invalid Conventional Commit subject at %s: %s\n' "$sha" "$subject" >&2
        result=1
    fi
done <<< "$subjects"
exit "$result"
