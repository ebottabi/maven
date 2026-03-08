# Skill: Debug

Systematic debugging workflow: reproduce the issue, isolate the cause, fix it, and verify the fix.

## Methodology

### Step 1: Understand the Symptom
- Parse the user's description: what's broken, when did it start, what's expected vs actual?
- Call `think` to form initial hypotheses (rank by likelihood)
- Identify the relevant area of the codebase using `grep_search` and `glob_search`

### Step 2: Reproduce
- Use `bash` to run the failing command, test, or scenario
- Capture the exact error message, stack trace, or incorrect output
- If the issue is intermittent, note the conditions under which it occurs
- Call `reflect`: can I reproduce it? If not, gather more context before proceeding.

### Step 3: Isolate
- Work from the error backward through the call chain:
  - Use `read_file` to examine the code at the error location
  - Use `grep_search` to trace function calls, variable usage, imports
  - Use `git` to check recent changes (`git log --oneline -20`, `git diff HEAD~5`)
- Narrow down: which specific line, condition, or data causes the failure?
- Call `think` to evaluate hypotheses against evidence. Eliminate impossible causes.

### Step 4: Identify Root Cause
- Distinguish between:
  - **Proximate cause**: the line that errors
  - **Root cause**: why that line receives bad input or state
- Call `reflect` with your diagnosis:
  - What's the root cause?
  - Is this a logic error, data issue, race condition, config problem, or dependency change?
  - Could this affect other parts of the system?

### Step 5: Fix
- Apply the minimal fix that addresses the root cause (not just the symptom)
- Use `code_edit` for targeted changes
- Don't refactor unrelated code — stay focused on the bug
- If the fix is non-obvious, add a brief comment explaining why

### Step 6: Verify
- Use `bash` to run the previously-failing scenario — confirm it passes
- Run the broader test suite to check for regressions
- If no test existed for this bug, suggest adding one (or write it if the test framework is clear)
- Call `reflect`: is the fix complete? Any edge cases remaining?

### Step 7: Report
- Summarize: symptom → root cause → fix → verification
- Note any related issues discovered during investigation
- Suggest preventive measures if applicable (better validation, tests, monitoring)

## Quality Checks
- [ ] Root cause identified (not just symptom patched)
- [ ] Fix is minimal and targeted
- [ ] Previously-failing case now passes
- [ ] No regressions in existing tests
- [ ] Explanation is clear enough for another developer

## Output
- Fix applied to codebase
- Diagnostic summary in conversation
- If complex: save investigation notes to `output/debug_notes.md`
