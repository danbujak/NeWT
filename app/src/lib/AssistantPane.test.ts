import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, beforeEach, expect, test } from 'vitest';
import AssistantPane from './AssistantPane.svelte';
import { chat, openPane, removeKey, resetChat } from './assistant.svelte.ts';
import type { ChatEvent } from './bindings.ts';
import { assistantStatus, fakeCore } from './testing.ts';

beforeEach(() => resetChat());
afterEach(() => clearMocks());

type Send = { emit: (event: ChatEvent) => void; text: string };

/** A core with `status`; each message sent is kept so the test can answer it. */
function core(status = assistantStatus(), over: Record<string, unknown> = {}) {
	const sends: Send[] = [];
	const calls = fakeCore({
		assistant_status: status,
		assistant_check: status,
		assistant_send: (args: Record<string, unknown>) => {
			const channel = args.onEvent as { onmessage: (event: ChatEvent) => void };
			sends.push({ emit: (e) => channel.onmessage(e), text: args.text as string });
			return null;
		},
		assistant_stop: null,
		...over
	});
	return { calls, sends };
}

function show() {
	openPane();
	render(AssistantPane);
}

async function type(text: string) {
	const box = await screen.findByRole('textbox', { name: 'Message' });
	await fireEvent.input(box, { target: { value: text } });
	return box as HTMLTextAreaElement;
}

async function ask(text: string) {
	const box = await type(text);
	await waitFor(() => expect(screen.getByRole('button', { name: 'Send' })).toBeEnabled());
	await fireEvent.keyDown(box, { key: 'Enter' });
}

const none = assistantStatus({ provider: null });

test('before a choice it shows the set-up, and no box to type in', async () => {
	core(none, {
		assistant_set_provider: assistantStatus()
	});
	show();
	expect(
		await screen.findByText('What you ask, and the figures needed to answer, are sent to Anthropic.')
	).toBeInTheDocument();
	expect(screen.queryByRole('textbox')).not.toBeInTheDocument();
	await fireEvent.click(screen.getByRole('button', { name: 'Use Claude plan' }));
	expect(await screen.findByRole('textbox', { name: 'Message' })).toBeInTheDocument();
});

test('says so when Claude Code is not installed, and checks again', async () => {
	const missing = assistantStatus({ provider: null, claude: 'not_installed', claude_path: null });
	const { calls } = core(missing);
	show();
	expect(
		await screen.findByText("Claude Code isn't installed. Install it to use your Claude plan, or set up an API key.")
	).toBeInTheDocument();
	expect(screen.queryByRole('button', { name: 'Use Claude plan' })).not.toBeInTheDocument();
	const before = calls.filter((c) => c.cmd === 'assistant_check').length;
	await fireEvent.click(screen.getByRole('button', { name: 'Check again' }));
	expect(calls.filter((c) => c.cmd === 'assistant_check')).toHaveLength(before + 1);
});

test('says so when Claude Code is signed out, and Send is off', async () => {
	core(assistantStatus({ claude: 'signed_out' }));
	show();
	expect(
		await screen.findByText(
			'Claude Code is installed but not signed in with a Claude plan. Sign in there, or set up an API key.'
		)
	).toBeInTheDocument();
	await type('Hello');
	expect(screen.getByRole('button', { name: 'Send' })).toBeDisabled();
});

test('shows the reply as it arrives, what was looked up, and what was sent', async () => {
	const { sends } = core();
	show();
	await ask('How am I doing?');
	expect(sends[0].text).toBe('How am I doing?');
	expect(screen.getByText('Thinking…')).toBeInTheDocument();
	sends[0].emit({ kind: 'looking', line: 'net worth' });
	expect(await screen.findByText('Looking up net worth…')).toBeInTheDocument();
	sends[0].emit({ kind: 'sent', summary: 'Net worth by type, CAD', content: '{"made":"up"}' });
	sends[0].emit({ kind: 'text', text: 'Up <b>a little</b>.' });
	sends[0].emit({ kind: 'done', kept: true });
	// Plain text: the tags are shown, not made into bold.
	expect(
		await screen.findByText('Up <b>a little</b>.', { selector: '.reply' })
	).toBeInTheDocument();
	expect(screen.getByText('Sent: 1 lookup')).toBeInTheDocument();
	expect(screen.getByText('Net worth by type, CAD')).toBeInTheDocument();
	expect(screen.getByText('{"made":"up"}')).toBeInTheDocument();
	expect(screen.queryByRole('status')).not.toBeInTheDocument();
	expect(screen.getByRole('textbox')).toHaveValue('');
});

test('Shift+Enter does not send', async () => {
	const { sends } = core();
	show();
	const box = await type('one');
	await fireEvent.keyDown(box, { key: 'Enter', shiftKey: true });
	expect(sends).toHaveLength(0);
});

test('a failed turn gives the text back and offers Try again', async () => {
	const { sends } = core();
	show();
	await ask('How am I doing?');
	sends[0].emit({
		kind: 'failed',
		error: 'network',
		line: "Couldn't reach Anthropic.",
		detail: 'made-up detail'
	});
	expect(await screen.findByText("Couldn't reach Anthropic.")).toBeInTheDocument();
	expect(screen.getByText('made-up detail')).toBeInTheDocument();
	expect(screen.getByRole('textbox')).toHaveValue('How am I doing?');
	await fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
	expect(sends.map((s) => s.text)).toEqual(['How am I doing?', 'How am I doing?']);
	expect(screen.getByRole('textbox')).toHaveValue('');
});

test('Stop asks the core to stop, and the turn says Stopped', async () => {
	const { calls, sends } = core();
	show();
	await ask('Long one');
	await fireEvent.click(screen.getByRole('button', { name: 'Stop' }));
	expect(calls.some((c) => c.cmd === 'assistant_stop')).toBe(true);
	sends[0].emit({ kind: 'stopped' });
	expect(await screen.findByText('Stopped')).toBeInTheDocument();
	expect(screen.getByRole('button', { name: 'Send' })).toBeEnabled();
});

test('New chat clears the messages, and a late reply is ignored', async () => {
	const { calls, sends } = core();
	show();
	await ask('First');
	await fireEvent.click(screen.getByRole('button', { name: 'New chat' }));
	sends[0].emit({ kind: 'text', text: 'Too late' });
	await waitFor(() => expect(screen.queryByText('First')).not.toBeInTheDocument());
	expect(screen.queryByText('Too late')).not.toBeInTheDocument();
	expect(calls.some((c) => c.cmd === 'assistant_new_chat')).toBe(true);
});

test('shows the cost an API key chat reports', async () => {
	const { sends } = core();
	show();
	await ask('Cost?');
	sends[0].emit({ kind: 'cost', about_usd: 'About US$0.04' });
	expect(await screen.findByText('About US$0.04')).toBeInTheDocument();
});

test('Escape closes the pane and goes no further', async () => {
	core();
	show();
	let outside = 0;
	const count = () => (outside += 1);
	window.addEventListener('keydown', count);
	await fireEvent.keyDown(await screen.findByRole('textbox'), { key: 'Escape' });
	window.removeEventListener('keydown', count);
	expect(chat.open).toBe(false);
	expect(outside).toBe(0);
});

test('an API key is checked and saved, then chosen', async () => {
	const saved = assistantStatus({ provider: 'api_key', api_key: true });
	const { calls } = core(none, {
		assistant_save_key: assistantStatus({ provider: null, api_key: true }),
		assistant_set_provider: saved
	});
	show();
	const box = await screen.findByLabelText('API key');
	await fireEvent.input(box, { target: { value: 'made-up-key' } });
	await fireEvent.click(screen.getByRole('button', { name: 'Save' }));
	expect(await screen.findByRole('textbox', { name: 'Message' })).toBeInTheDocument();
	expect(calls).toContainEqual({ cmd: 'assistant_save_key', args: { key: 'made-up-key' } });
	expect(calls).toContainEqual({ cmd: 'assistant_set_provider', args: { provider: 'api_key' } });
});

test('a refused key is reported under the box and nothing is chosen', async () => {
	const { calls } = core(none, {
		assistant_save_key: () => {
			throw { field: null, message: 'Anthropic refused the API key.' };
		}
	});
	show();
	await fireEvent.input(await screen.findByLabelText('API key'), {
		target: { value: 'made-up-key' }
	});
	await fireEvent.click(screen.getByRole('button', { name: 'Save' }));
	expect(await screen.findByText('Anthropic refused the API key.')).toBeInTheDocument();
	expect(calls.some((c) => c.cmd === 'assistant_set_provider')).toBe(false);
});

test('with the plan in trouble and a key saved, the key can be used instead', async () => {
	const { calls } = core(assistantStatus({ claude: 'signed_out', api_key: true }), {
		assistant_set_provider: assistantStatus({ provider: 'api_key', api_key: true })
	});
	show();
	await fireEvent.click(await screen.findByRole('button', { name: 'Use API key' }));
	expect(calls).toContainEqual({ cmd: 'assistant_set_provider', args: { provider: 'api_key' } });
});

test('a choice that fails leaves the messages the core still has', async () => {
	const { sends } = core(assistantStatus({ provider: 'api_key', api_key: true }), {
		assistant_remove_key: () => {
			throw { field: null, message: "Couldn't use the computer's keychain." };
		}
	});
	show();
	await ask('Kept');
	sends[0].emit({ kind: 'done', kept: true });
	await removeKey();
	expect(screen.getByText('Kept')).toBeInTheDocument();
	expect(await screen.findByText("Couldn't use the computer's keychain.")).toBeInTheDocument();
});

test('the set-up, which has no box, takes the focus so that Escape works', async () => {
	core(none);
	show();
	await screen.findByText('Claude plan');
	expect(document.activeElement).toBe(screen.getByRole('complementary', { name: 'Chat' }));
});

const listed = (path: string) => ({ path, name: path.split('/').pop() as string, size: '12 KB' });

/** A core that attaches anything, and a dialog that picks `picks` in turn. */
function withFiles(...picks: string[][]) {
	const attached: string[][] = [];
	const files: unknown[] = [];
	const made = core(undefined, {
		'plugin:dialog|open': () => picks.shift() ?? null,
		assistant_attach: (args: Record<string, unknown>) => {
			const paths = args.paths as string[];
			attached.push(paths);
			return paths.map(listed);
		},
		assistant_send: (args: Record<string, unknown>) => {
			const channel = args.onEvent as { onmessage: (event: ChatEvent) => void };
			made.sends.push({ emit: (e) => channel.onmessage(e), text: args.text as string });
			files.push(args.files);
			return null;
		}
	});
	return { ...made, attached, files };
}

async function pick() {
	await fireEvent.click(await screen.findByRole('button', { name: 'Attach' }));
}

const whole = 'The whole file is sent to Claude, including any names and account numbers on it.';

test('attached files are listed before Send, can be removed, and go with the message', async () => {
	const { sends, files, attached } = withFiles(['/made-up/a.pdf'], ['/made-up/b.csv']);
	show();
	await pick();
	expect(await screen.findByText('a.pdf')).toBeInTheDocument();
	expect(screen.getByText(whole)).toBeInTheDocument();
	await pick();
	expect(await screen.findByText('b.csv')).toBeInTheDocument();
	// The limits are checked on everything listed.
	expect(attached[1]).toEqual(['/made-up/a.pdf', '/made-up/b.csv']);

	await fireEvent.click(screen.getByRole('button', { name: 'Remove a.pdf' }));
	expect(screen.queryByText('a.pdf')).not.toBeInTheDocument();

	// Files alone can be sent.
	await waitFor(() => expect(screen.getByRole('button', { name: 'Send' })).toBeEnabled());
	await fireEvent.click(screen.getByRole('button', { name: 'Send' }));
	await waitFor(() => expect(sends).toHaveLength(1));
	expect(files[0]).toEqual(['/made-up/b.csv']);
	expect(screen.queryByText(whole)).not.toBeInTheDocument();
	const sent = screen.getByRole('list', { name: 'Attached files' });
	expect(sent).toHaveTextContent('b.csv 12 KB');
});

test('a failed turn puts its files back, and Try again takes them again', async () => {
	const { sends, files } = withFiles(['/made-up/a.pdf']);
	show();
	await pick();
	await screen.findByText('a.pdf');
	await ask('Read this');
	await waitFor(() => expect(sends).toHaveLength(1));
	sends[0].emit({ kind: 'failed', error: 'network', line: 'Couldn’t reach.', detail: null, resets: null });
	expect(await screen.findByRole('button', { name: 'Remove a.pdf' })).toBeInTheDocument();
	await fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
	await waitFor(() => expect(sends).toHaveLength(2));
	expect(sends[1].text).toBe('Read this');
	expect(files[1]).toEqual(['/made-up/a.pdf']);
	expect(screen.queryByRole('button', { name: 'Remove a.pdf' })).not.toBeInTheDocument();
});

test('files over a limit are refused and the list stays', async () => {
	let calls = 0;
	core(undefined, {
		'plugin:dialog|open': () => ['/made-up/a.pdf'],
		assistant_attach: (args: Record<string, unknown>) => {
			calls += 1;
			if (calls > 1) throw { message: 'Attach at most 5 files at once.', field: null };
			return (args.paths as string[]).map(listed);
		}
	});
	show();
	await pick();
	await screen.findByText('a.pdf');
	await pick();
	expect(await screen.findByText('Attach at most 5 files at once.')).toBeInTheDocument();
	expect(screen.getByText('a.pdf')).toBeInTheDocument();
});

test('a file picked while a turn fails is added to the ones put back', async () => {
	let release = () => {};
	const picks = [['/made-up/a.pdf'], ['/made-up/b.pdf']];
	let held = false;
	const sends: ((event: ChatEvent) => void)[] = [];
	core(undefined, {
		'plugin:dialog|open': () => picks.shift() ?? null,
		assistant_attach: async (args: Record<string, unknown>) => {
			const paths = args.paths as string[];
			if (paths.includes('/made-up/b.pdf') && !held) {
				held = true;
				await new Promise<void>((done) => (release = done));
			}
			return paths.map(listed);
		},
		assistant_send: (args: Record<string, unknown>) => {
			const channel = args.onEvent as { onmessage: (event: ChatEvent) => void };
			sends.push((e) => channel.onmessage(e));
			return null;
		}
	});
	show();
	await pick();
	await screen.findByText('a.pdf');
	await ask('Read this');
	await waitFor(() => expect(sends).toHaveLength(1));
	await pick();
	await waitFor(() => expect(held).toBe(true));
	sends[0]({ kind: 'stopped' });
	release();
	expect(await screen.findByRole('button', { name: 'Remove b.pdf' })).toBeInTheDocument();
	expect(screen.getByRole('button', { name: 'Remove a.pdf' })).toBeInTheDocument();
});
