# Actual native Git worktree GUI smoke

**Integrated seventh-round debug executable**, SHA-256 `70c47a711189ed7f5cee4806a53ee4f4e8c4cfbeb2f2b4cc50ece29447b43659`. Root integrated test suite: 168 passed. Actual Linux GPUI/X11/Xvfb + software Vulkan 1440×1000; Git 2.56.1. Runtime intentionally absent: no agent, network or user repositories/credentials accessed. Every directory below is a disposable synthetic folder under the system temp directory and every file was created specifically for this test. Controls were clicked on the native app window using real X11 input.

## Registered rows and safety details

A temporary primary repository on branch main with one committed synthetic tracked file and an ignore rule was created via system Git. Five real linked worktrees were registered: clean to open, clean to remove, dirty, locked with reason, and ignored-file. Git→工作树 showed branch name, exact path, full HEAD, primary/current indicators. The locked entry displayed its actual lock reason and offered only open, not remove.

![Structured registered worktrees](screenshots/worktrees/04-worktrees.png)

![Locked row without removal button](screenshots/worktrees/05-locked-rows.png)

## Dirty and ignored data refused

Clicked 移除工作树… on c-dirty, then deliberate 确认移除 for the disposable modified file. GUI refused with the dirty/untracked/ignored status warning. Actual Git status remained ` M tracked.txt` and its exact synthetic modified content was preserved. Later repeated with e-ignored containing only an ignored file; actual Git status remained `!! ignored.txt` and the original hidden synthetic marker was preserved.

![Dirty file refused](screenshots/worktrees/07-dirty-refused.png)

![Ignored file refused](screenshots/worktrees/18-ignored-refused.png)

## Open registered worktree and preserve Studio session

Clicked 打开为项目 on a-open-clean. Studio opened it as current project and retained the primary as a recent project. Actual Git verified primary remained on main and linked worktree remained on a-open-clean, with no checkout of the original. Created a new local Studio session and typed an unsent synthetic draft `RETAIN_SYNTHETIC_WORKTREE_DRAFT`. Returned to primary, selected removal of a-open-clean and clicked confirm; Studio refused because target has session/history. The actual linked directory and its tracked file remained, including the draft in the persisted Studio profile.

![Opened existing worktree](screenshots/worktrees/08-opened-clean.png)

![Studio session and history removal refusal](screenshots/worktrees/12-session-refused.png)

## Actual clean worktree removal with explicit consent

Selected a *different*, unused, clean linked worktree b-remove-clean. Verified Git status was empty including ignored files. First click only displayed confirmation; its directory was still present. The integrated warning explicitly instructs user to stop all external editors/terminal writes, check for local files to keep and explains that Studio cannot lock external concurrent writes. After clicking 确认移除, the GUI showed success and its row disappeared. Verified independently with Git and filesystem that:
- selected linked directory and registered worktree disappeared;
- `refs/heads/b-remove-clean` still existed;
- the primary HEAD, current branch, tracked file contents, status and **all existing branch refs** were unchanged;
- the dirty, ignored, locked and associated-session targets still existed unchanged.

![Explicit confirmation, external-write warning](screenshots/worktrees/14-clean-confirm.png)

![Clean removal success](screenshots/worktrees/15-clean-removed.png)

## Actual creation

Entered f-gui-created and a new disposable directory into the GUI creation form, clicked 创建分支与工作树. Verified the directory, tracked file, real Git worktree registration and branch were created and clean, primary branch still main. Final exact state checks also verified all prior preserved state and the removed worktree's branch; no unexpected changes. No GUI panic recorded.

![Newly registered worktree](screenshots/worktrees/22-created-row.png)

Scope: this is an actual X11 user-facing test with running app and system Git, not a mockup or claim about Windows. It does not simulate an adversarial writer racing the non-force Git command. The independent core tests additionally cover malformed NUL protocol, hidden index flags, stale/detached/prunable and symlink targets; see [WORKTREES.md](WORKTREES.md).
