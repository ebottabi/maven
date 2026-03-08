# Skill: Implement

Build a feature or component from requirements. Follow a structured approach: understand, plan, implement, test, deliver.

## Methodology

### Step 1: Understand the Requirements
- Parse the user's request into concrete acceptance criteria
- Identify the target language, framework, and codebase conventions
- Use `grep_search` and `glob_search` to understand existing patterns
- Use `read_file` to examine related code, configs, and tests
- Call `think` to clarify any ambiguities before writing code

### Step 2: Plan the Implementation
- Call `think` to outline:
  - Which files need to be created or modified
  - What the public API / interface looks like
  - What edge cases exist
  - What dependencies are needed
  - What tests should verify correctness
- If the plan affects multiple files or systems, use `ask_user` to confirm approach

### Step 3: Implement
- Write code that follows the project's existing conventions (style, naming, structure)
- Use `code_edit` for modifications to existing files
- Use `write_file` for new files
- Keep changes minimal and focused — don't refactor unrelated code
- Handle errors at system boundaries, trust internal code
- Add comments only where logic isn't self-evident

### Step 4: Validate
- Use `bash` to run the project's test suite (detect test runner from package.json, Cargo.toml, Makefile, etc.)
- Use `bash` to run linters or type checkers if configured
- Use `read_file` to verify the output looks correct
- Call `reflect` to assess: does the implementation satisfy all acceptance criteria?

### Step 5: Deliver
- Summarize what was built and where
- List files created/modified
- Note any decisions made and trade-offs
- Suggest follow-up work if applicable (tests to add, docs to update, etc.)

## Quality Checks
- [ ] Follows existing code conventions (indentation, naming, imports)
- [ ] No unnecessary abstractions or over-engineering
- [ ] Error handling at boundaries, not internally
- [ ] No secrets, credentials, or hardcoded environment-specific values
- [ ] Tests pass (or new tests written if test infrastructure exists)

## Output
- Code changes applied to the codebase
- Summary of changes in the conversation
- If substantial: save a brief description to `output/implementation_notes.md`

## Anti-Patterns to Avoid
- Don't create utility functions for one-time operations
- Don't add feature flags or backwards-compat shims when you can just change the code
- Don't add docstrings or type annotations to code you didn't change
- Don't refactor surrounding code unless explicitly asked
- Don't guess at requirements — use `ask_user` when ambiguous
