# Skill: Automate

Identify repetitive work and build automation for it. Script, validate, document.

## Methodology

### Step 1: Understand the Task
- What is being done manually today?
- How often is it done? (daily, weekly, on-demand, triggered by event)
- What are the inputs? (files, data, user decisions, external triggers)
- What are the outputs? (reports, notifications, file changes, API calls)
- What are the failure modes? (what can go wrong, what's the cost of failure)
- Use `ask_user` to clarify requirements and constraints

### Step 2: Design the Automation
- Call `think` to plan:
  - What tool/language is appropriate? (bash script, Python, Makefile, etc.)
  - What's the trigger? (cron, webhook, manual invocation, file watcher)
  - What are the steps in sequence?
  - What needs error handling? What can fail silently?
  - What needs logging? What needs alerting?
  - What credentials or configs are needed?
- Choose the simplest approach that handles the requirements:
  - Single bash script for linear workflows
  - Python for complex logic, API calls, or data processing
  - Makefile for build-related automation
  - Don't over-engineer — a 20-line script beats a framework

### Step 3: Implement
- Use `write_file` to create the script/automation
- Include:
  - Shebang and permissions (`#!/bin/bash`, `set -euo pipefail`)
  - Input validation (check required args, files, env vars)
  - Error handling (fail fast with clear messages)
  - Logging (echo key steps so failures are diagnosable)
  - Idempotency where possible (safe to re-run)
- Use `bash` to test the script with sample inputs
- Use `code_edit` to fix issues found during testing

### Step 4: Validate
- Run the automation end-to-end with realistic inputs
- Test failure modes:
  - Missing inputs
  - Network errors (if applicable)
  - Permission issues
  - Partial completion (is cleanup needed?)
- Call `reflect`: does it handle all the cases the user described?

### Step 5: Document & Deliver
- Add a usage comment/header to the script:
  ```
  # Usage: ./script.sh <arg1> <arg2>
  # Runs: daily via cron
  # Requires: SLACK_WEBHOOK_URL env var
  ```
- Summarize:
  - What it does
  - How to run it
  - How to schedule it (cron entry, systemd timer, etc.)
  - What to monitor (log location, expected output)
  - How to disable or modify it

## Quality Checks
- [ ] Script has error handling (`set -euo pipefail` or equivalent)
- [ ] Input validation for all required parameters
- [ ] No hardcoded secrets (use env vars or config files)
- [ ] Idempotent where possible (safe to re-run)
- [ ] Tested with realistic inputs
- [ ] Usage documentation in the script header
- [ ] Failure modes identified and handled

## Output
- Script/automation saved to appropriate location
- Usage instructions in conversation
- If complex: save documentation to `reports/automation_{name}.md`

## Anti-Patterns
- Don't build a framework when a script will do
- Don't add configuration for things that won't change
- Don't swallow errors silently — fail fast with clear messages
- Don't require manual steps in the middle of an automated workflow
- Don't assume the environment — check for required tools and permissions
