# GitHub Issues

Tickets and specs live in [`27mfp/fm-scoutr` on GitHub](https://github.com/27mfp/fm-scoutr/issues).
Use the GitHub integration or `gh` from the repository root. Check the target with
`gh repo view --json nameWithOwner` before the first write, especially from a fork.

## Tickets and specs

- When a skill says to publish to the issue tracker, create a GitHub issue with
  `gh issue create --title "..." --body-file <file>`. Put the full Markdown body in the file.
- When a skill says to fetch a ticket, run
  `gh issue view <number> --json number,title,body,labels,comments`.
- List issues with `gh issue list --json number,title,body,labels,comments` and add the
  appropriate `--state` and `--label` filters.
- Use `gh issue edit <number> --add-label <label>` or `--remove-label <label>` to update triage.
- For a closure, post the explanation with `gh issue comment <number> --body-file <file>`
  before running `gh issue close <number>`.

## Relationships and blocking

Use GitHub sub-issues and native issue dependencies when available.

- Create a child issue with `gh issue create --parent <parent> ...` or attach an existing child
  with `gh issue edit <parent> --add-sub-issue <child>`. With an older CLI, send
  `POST repos/27mfp/fm-scoutr/issues/<parent>/sub_issues` via `gh api` with
  `-F sub_issue_id=<child-database-id>`. Where sub-issues are unavailable, add the child to the
  parent's task list and write `Part of #<parent>` in the child issue.
- Set dependencies with `gh issue create --blocked-by <n>,<n> ...` or
  `gh issue edit <child> --add-blocked-by <blocker>`. With an older CLI, send
  `POST repos/27mfp/fm-scoutr/issues/<child>/dependencies/blocked_by` via `gh api` with
  `-F issue_id=<blocker-database-id>`. Where dependencies are unavailable, write
  `Blocked by: #<n>, #<n>` in the child issue.
- Look up numeric database IDs with
  `gh api repos/27mfp/fm-scoutr/issues/<n> --jq .id`.
- A ticket is unblocked when all blockers are closed. To count open blockers, run
  `gh api repos/27mfp/fm-scoutr/issues/<n> --jq .issue_dependencies_summary.blocked_by`
  or filter the `blockedBy` nodes from `gh issue view <n> --json blockedBy` by state.

## Pull requests as a triage surface

**Issues are the request surface; PRs are triage-only.** An external PR is a work product, not a
request: it gets labels and states only when a maintainer decides to adopt it. Use `gh pr view`,
`gh pr list`, `gh pr diff`, `gh pr comment`, `gh pr edit` and `gh pr close` or the corresponding
GitHub integration. Identify external authors by association with the repository.
GitHub shares issue and PR numbers. Resolve a bare number by checking both surfaces.

## Wayfinding

A wayfinding map is a GitHub issue with the `wayfinder:map` label and sections for notes,
decisions and open questions. Use sub-issues for its tickets and label each
`wayfinder:<type>` with `research`, `prototype`, `grilling` or `task` as the type. These labels are
additive: they say what kind of work a child is, while
[`triage-labels.md`](triage-labels.md) says what it needs next.

Take the first open child in map order with zero open blockers and no assignee. Claim it with
`gh issue edit <n> --add-assignee @me`. Resolve it by posting the outcome and closing the issue,
then add a link and a short decision summary to the map.
