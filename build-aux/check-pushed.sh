#!/bin/sh
# Stops, with a message that says why, unless everything in this clone is on GitHub: no change
# that isn't committed, and no commit that isn't pushed. Run before installing a build made from
# it, so that nothing is installed that only this computer has.
#
# Usage: build-aux/check-pushed.sh
set -eu

cd "$(dirname "$0")/.."

fail() {
	echo "gestos: $*" >&2
	echo "gestos: Nothing was installed. Everything that's installed has to be on GitHub first." >&2
	exit 1
}

# A copy without Git, like a release's source, has nothing to push.
git rev-parse --is-inside-work-tree >/dev/null 2>&1 || exit 0

if [ -n "$(git status --porcelain --untracked-files=normal)" ]; then
	git status --short >&2
	fail "There are changes that aren't committed. Commit them and push them first."
fi

git fetch -q origin 2>/dev/null || fail "GitHub can't be reached, so it can't be checked that everything is pushed."

branch=$(git symbolic-ref -q --short HEAD || true)
if [ -z "$branch" ]; then
	# Not on a branch, as after checking out a commit: it has to be on one of GitHub's.
	[ -n "$(git branch -r --contains HEAD 2>/dev/null)" ] ||
		fail "The commit checked out, $(git rev-parse --short HEAD), isn't on GitHub. Put it on a branch and push it first."
	exit 0
fi

upstream=$(git rev-parse --abbrev-ref --symbolic-full-name "@{u}" 2>/dev/null || true)
[ -n "$upstream" ] || fail "The branch $branch isn't on GitHub. Push it first, with: git push -u origin $branch"

ahead=$(git rev-list --count "$upstream..HEAD")
[ "$ahead" -eq 0 ] || fail "The branch $branch has $ahead commit(s) that aren't on GitHub. Push them first, with: git push"
