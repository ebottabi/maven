# Skill: Code Review

Review code for correctness, security, performance, and maintainability. Provide actionable feedback.

## Methodology

### Step 1: Understand Context
- What is this code supposed to do? Read the PR description, commit messages, or user's explanation
- Use `git` to see the diff (`git diff`, `git log --oneline`)
- Use `read_file` to examine the changed files in full (not just the diff)
- Use `grep_search` to understand how changed code integrates with the rest of the codebase

### Step 2: Review for Correctness
- Does the code do what it claims to do?
- Are edge cases handled? (null/empty inputs, boundary values, error conditions)
- Are there off-by-one errors, race conditions, or logic inversions?
- Do new functions have the right return types and error handling?
- If there are tests, do they test the right things? Are important cases missing?

### Step 3: Review for Security
- Check for OWASP top 10: injection, XSS, broken auth, sensitive data exposure
- Are user inputs validated and sanitized at system boundaries?
- Are secrets kept out of code, logs, and error messages?
- Are permissions checked where needed?
- Is there proper escaping for SQL, HTML, shell commands?

### Step 4: Review for Performance
- Any N+1 query patterns or unbounded loops?
- Are there unnecessary allocations, copies, or serialization?
- Could any operation block the event loop or hold locks too long?
- Are database queries using indexes effectively?
- Is there appropriate use of caching, pagination, or streaming?

### Step 5: Review for Maintainability
- Is the code clear to someone seeing it for the first time?
- Are names descriptive and consistent with the codebase?
- Is there unnecessary complexity, over-abstraction, or premature optimization?
- Are there magic numbers, hardcoded values, or implicit assumptions?
- Does it follow the project's conventions and patterns?

### Step 6: Deliver Feedback
Structure the review as:

**Summary**: One-sentence overall assessment (approve, request changes, or needs discussion)

**Critical Issues** (must fix):
- Security vulnerabilities, correctness bugs, data loss risks

**Suggestions** (should fix):
- Performance issues, error handling gaps, missing edge cases

**Nits** (optional):
- Style, naming, minor simplifications

For each issue:
- Point to the specific file and line
- Explain WHY it's a problem (not just what to change)
- Suggest a fix or alternative approach

## Quality Checks
- [ ] Read the full context, not just the diff
- [ ] Checked correctness, security, performance, and maintainability
- [ ] Every criticism comes with a reason and suggestion
- [ ] Distinguished critical issues from suggestions from nits
- [ ] Acknowledged what's done well (not just problems)

## Output
- Structured review in the conversation
- If requested: save to `reports/code_review.md`
