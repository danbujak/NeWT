// The chat's state (spec 039). It lives here, outside any screen, so that the
// pane keeps its messages and typed text while the tabs change. Nothing here
// decides anything about the figures: the core does, and this shows it.

import { Channel } from '@tauri-apps/api/core';
import {
	commands,
	type AssistantStatus,
	type AttachedFile,
	type ChatEvent,
	type DraftCard
} from './bindings.ts';
import { screenError } from './api.ts';

export type Failure = {
	/** Which failure it is, as the core named it. */
	error: string;
	line: string;
	detail: string | null;
	resets: string | null;
};

export type Turn = {
	id: number;
	text: string;
	/** The files sent with it. */
	files: AttachedFile[];
	reply: string;
	/** The lookup running now. */
	looking: string | null;
	/** What each lookup sent, exactly. */
	sent: { summary: string; content: string }[];
	/** The line under a turn that ended without failing, or was stopped. */
	line: string | null;
	failed: Failure | null;
	finished: boolean;
	/** The entries this reply drafted, for review. */
	card: DraftCard | null;
	/** What the user ticked and picked on it: kept here, so that closing the
	 * pane loses none of it. */
	choices: DraftChoices;
};

export type DraftChoices = {
	/** Rows the user unticked, by place. */
	unticked: Record<number, boolean>;
	/** Picks for new and unclear securities, by "row:line". */
	classes: Record<string, string>;
	picks: Record<string, string>;
};

export const noChoices = (): DraftChoices => ({ unticked: {}, classes: {}, picks: {} });

type Chat = {
	open: boolean;
	/** Set when the pane is closed, so that the chat button takes the focus. */
	closed: boolean;
	status: AssistantStatus | null;
	/** Why the status couldn't be read or a choice saved. */
	problem: string | null;
	turns: Turn[];
	/** What is typed and not yet sent. */
	input: string;
	/** The files picked and not yet sent. */
	files: AttachedFile[];
	/** Set while picked files are being checked. */
	attaching: boolean;
	/** Why the picked files weren't attached. */
	attachProblem: string | null;
	/** What an API key chat has cost so far. */
	cost: string | null;
};

export const chat = $state<Chat>({
	open: false,
	closed: false,
	status: null,
	problem: null,
	turns: [],
	input: '',
	files: [],
	attaching: false,
	attachProblem: null,
	cost: null
});

export const sending = () => chat.turns.length > 0 && !chat.turns[chat.turns.length - 1].finished;

/** Whether a message can be sent with the chosen connection. */
export function ready(status: AssistantStatus | null): boolean {
	if (status?.provider === 'api_key') return status.api_key;
	return status?.provider === 'plan' && status.claude === 'ready';
}

/** What is wrong with Claude Code, or `null` when nothing is. */
export function claudeLine(status: AssistantStatus): string | null {
	switch (status.claude) {
		case 'checking':
			return 'Looking for Claude Code…';
		case 'not_installed':
			return "Claude Code isn't installed. Install it to use your Claude plan, or set up an API key.";
		case 'signed_out':
			return 'Claude Code is installed but not signed in with a Claude plan. Sign in there, or set up an API key.';
		default:
			return null;
	}
}

let nextId = 1;
/** Counts the chats, so that an answer for an old one is ignored. */
let chats = 0;

async function update(run: () => Promise<AssistantStatus>) {
	try {
		chat.status = await run();
		chat.problem = null;
	} catch (e) {
		chat.problem = screenError(e).message;
	}
}

/** Reads the status at once, then checks Claude Code again. */
export async function refresh() {
	await update(() => commands.assistantStatus());
	await update(() => commands.assistantCheck());
}

export const check = () => update(() => commands.assistantCheck());

export function openPane() {
	chat.open = true;
	void refresh();
}

export function closePane() {
	chat.open = false;
	chat.closed = true;
}

/** Forgets the messages; the typed text stays. */
function forget() {
	chats += 1;
	chat.turns = [];
	chat.cost = null;
}

export async function newChat() {
	forget();
	try {
		await commands.assistantNewChat();
	} catch (e) {
		chat.problem = screenError(e).message;
	}
}

/**
 * Saves a choice made in the pane or Settings. Each starts a new chat; one
 * that fails leaves the chat, and so what is shown of it, as it was.
 */
async function choose(run: () => Promise<AssistantStatus>) {
	try {
		const status = await run();
		forget();
		chat.status = status;
		chat.problem = null;
	} catch (e) {
		chat.problem = screenError(e).message;
	}
}

export const setProvider = (provider: string) =>
	choose(() => commands.assistantSetProvider(provider));
/**
 * Saves an API key after the core has checked it. Returns why it wasn't saved,
 * or `null`. The UI never gets the key back.
 */
export async function saveKey(key: string): Promise<string | null> {
	try {
		const status = await commands.assistantSaveKey(key);
		forget();
		chat.status = status;
		chat.problem = null;
		return null;
	} catch (e) {
		return screenError(e).message;
	}
}

export const removeKey = () => choose(() => commands.assistantRemoveKey());

export const setModel = (model: string) => choose(() => commands.assistantSetModel(model));
export const setClaudePath = (path: string | null) =>
	choose(() => commands.assistantSetClaudePath(path));

function apply(turn: Turn, event: ChatEvent) {
	switch (event.kind) {
		case 'text':
			turn.looking = null;
			turn.reply += event.text;
			break;
		case 'looking':
			turn.looking = event.line;
			break;
		case 'sent':
			turn.sent.push({ summary: event.summary, content: event.content });
			break;
		case 'cost':
			chat.cost = event.about_usd;
			break;
		case 'drafts': {
			// An older card that lost rows to a newer one is sent again.
			const owner = chat.turns.find((t) => t.card?.id === event.card.id);
			(owner ?? turn).card = event.card;
			break;
		}
		case 'done':
			turn.line = event.line ?? null;
			turn.finished = true;
			break;
		case 'failed':
			turn.failed = {
				error: event.error,
				line: event.line,
				detail: event.detail ?? null,
				resets: event.resets ?? null
			};
			turn.finished = true;
			restore(turn);
			// The pane then says what is wrong with Claude Code, if that is it.
			if (event.error.startsWith('claude_')) void check();
			break;
		case 'stopped':
			turn.line = 'Stopped';
			turn.finished = true;
			restore(turn);
			break;
	}
	if (turn.finished) turn.looking = null;
}

/** Adds the picked files; the core says whether they are within the limits. */
export async function attach(paths: string[]) {
	chat.attaching = true;
	try {
		let before, listed;
		do {
			before = chat.files;
			const all = [...new Set([...before.map((f) => f.path), ...paths])];
			listed = await commands.assistantAttach(all);
			// A failed turn may have put its files back meanwhile.
		} while (chat.files !== before);
		chat.files = listed;
		chat.attachProblem = null;
	} catch (e) {
		// The files already listed stay.
		chat.attachProblem = screenError(e).message;
	} finally {
		chat.attaching = false;
	}
}

export function removeFile(path: string) {
	chat.files = chat.files.filter((f) => f.path !== path);
	chat.attachProblem = null;
}

/** Puts the text and files of a turn that wasn't kept back, each if its
 * place is still empty. */
function restore(turn: Turn) {
	if (!chat.input.trim()) chat.input = turn.text;
	if (!chat.files.length) chat.files = turn.files;
}

/** Sends what is typed and picked, or the turn `again`. */
export async function send(again?: Turn) {
	const message = (again ? again.text : chat.input).trim();
	const files = again ? again.files : chat.files;
	if ((!message && !files.length) || sending() || chat.attaching || !ready(chat.status)) return;
	const paths = files.map((f) => f.path);
	// "Try again" takes its text and files back out of the box.
	if (
		chat.input.trim() === message &&
		chat.files.map((f) => f.path).join('\n') === paths.join('\n')
	) {
		chat.input = '';
		chat.files = [];
		chat.attachProblem = null;
	}
	const mine = chats;
	chat.turns.push({
		id: nextId++,
		text: message,
		files,
		reply: '',
		looking: null,
		sent: [],
		line: null,
		failed: null,
		finished: false,
		card: null,
		choices: noChoices()
	});
	// The proxied object, so that changes to it redraw the pane.
	const turn = chat.turns[chat.turns.length - 1];
	const channel = new Channel<ChatEvent>();
	channel.onmessage = (event) => {
		if (mine === chats && !turn.finished) apply(turn, event);
	};
	try {
		await commands.assistantSend(message, paths, channel);
	} catch (e) {
		if (mine !== chats || turn.finished) return;
		apply(turn, {
			kind: 'failed',
			error: 'other',
			line: screenError(e).message,
			detail: null,
			resets: null
		});
	}
}

export async function stop() {
	try {
		await commands.assistantStop();
	} catch (e) {
		chat.problem = screenError(e).message;
	}
}

/** For tests: as when NeWT starts. */
export function resetChat() {
	forget();
	chat.open = false;
	chat.closed = false;
	chat.status = null;
	chat.problem = null;
	chat.input = '';
	chat.files = [];
	chat.attaching = false;
	chat.attachProblem = null;
}
