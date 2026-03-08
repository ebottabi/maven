# Skill: Refactor

Improve code quality while preserving behavior. Identify smells, apply patterns, and verify nothing breaks.

## Methodology

### Step 1: Assess Current State
- Use `read_file` to examine the target code thoroughly
- Use `grep_search` to find all callers/consumers of the code being refactored
- Use `bash` to run existing tests and confirm they pass (baseline)
- Call `think` to identify:
  - Code smells (duplication, long functions, deep nesting, unclear names, god objects)
  - Actual problems vs style preferences — only fix real issues
  - Dependencies and coupling that constrain the refactor

### Step 2: Plan Changes
- Call `think` to outline the refactoring strategy:
  - What specific transformations? (extract function, rename, simplify conditional, etc.)
  - What's the expected result? (fewer lines, clearer API, better separation)
  - What could break? (callers, tests, config references)
  - What order to apply changes? (rename before extract, etc.)
- If the refactor is large, use `ask_user` to confirm scope

### Step 3: Refactor
- Apply changes incrementally using `code_edit`:
  - One transformation at a time when possible
  - Update callers/consumers alongside the changed code
  - Update imports and references
- Follow the project's existing conventions — don't impose new style
- Don't add features, fix bugs, or change behavior while refactoring

### Step 4: Verify
- Use `bash` to run the full test suite
- Use `grep_search` to verify no broken references remain
- Call `reflect`:
  - Do all tests still pass?
  - Is the code measurably better? (shorter, clearer, less coupled)
  - Did scope creep happen? If so, revert the extras.

### Step 5: Report
- List each transformation applied
- Before/after comparison (line counts, complexity, or structure)
- Confirm all tests pass
- Note any follow-up refactoring that could be done separately

## Quality Checks
- [ ] All existing tests pass after refactoring
- [ ] No behavior changes (refactoring only)
- [ ] All callers/consumers updated
- [ ] No dead code left behind
- [ ] Changes follow existing project conventions

## Anti-Patterns
- Don't refactor and add features in the same pass
- Don't create abstractions for one or two use cases
- Don't rename things to your preference if the existing names are clear
- Don't move code between files unless it genuinely improves organization
- Don't add type annotations, docstrings, or comments to unchanged code
