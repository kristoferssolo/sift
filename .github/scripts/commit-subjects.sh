set -euo pipefail

subjects=$(git log --no-merges --format='%h %s' "${BASE_SHA:?}..${HEAD_SHA:?}")
pattern='^(feat|fix|perf|refactor|docs|test|build|ci|chore|revert)(\([^()[:space:]]+\))?!?: [^[:space:]].*$'
result=0
while read -r sha subject; do
    if [[ -n $sha && ! $subject =~ $pattern ]]; then
        printf 'Invalid Conventional Commit subject at %s: %s\n' "$sha" "$subject" >&2
        result=1
    fi
done <<< "$subjects"
exit "$result"
