# Ternlet v1.19.0 — Parallel Agents

Give different tabs different jobs. Ask Codex to compare train departures, ask Claude to check museum opening times, and work on a trip plan in Canvas. You can keep browsing while the agents work.

![Two independent approvals in Ternlet for Windows](../site/parallel-agents/reviews.png)

## Follow every task from one place

Select **Agents** in the toolbar or press **Ctrl+Shift+K**. See which tasks are working, waiting for a decision or queued. Open a row to visit its tab. Choose **Review** to check the agent, destination and action before you decide. Stopping a task leaves your other tabs running. **Stop all agents** asks before cancelling running and queued work.

## Pick up where you left off

Each regular tab keeps its conversation, draft, provider and model settings. Open the same site twice to work on two different questions. Pinning and moving a tab keep its chat with it. Duplicating the tab starts a separate chat.

Turn on **Restore previous tabs on startup** to bring conversations back with their tabs. Earlier chats remain in history. If you quit with work in progress, Ternlet marks it interrupted. Review the page and prompt before starting again. Pending permissions and actions never resume automatically.

## Choose your limits

Open **Settings → Parallel Agents** to choose how many agents can work at once, when idle connections disconnect and which background events get your attention. Ternlet starts with three slots and a 15-minute idle timeout. Waiting for approval normally frees a slot for another task. Provider quotas and usage charges still apply.

## Check what each agent can access

With **Active Tab Only**, each embedded agent works on the tab where you sent the prompt and any regular tabs you attached. A different site can require fresh confirmation. Competing edits to the same saved tool need a fresh review. InPrivate pages stay outside browser tool access and chat restore. Messages typed into an InPrivate chat still go to the provider.

Read the [Parallel Agents guide](agent-tasks.md) and [profile migration notes](storage.md) for examples and recovery steps.

*The screenshot shows native Ternlet with local example sites and a simulated provider.*
