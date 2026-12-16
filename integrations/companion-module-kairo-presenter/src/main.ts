import os from 'node:os'
import {
	InstanceBase,
	InstanceStatus,
	combineRgb,
	type CompanionPresetDefinitions,
	type CompanionPresetSection,
	type SomeCompanionConfigField,
} from '@companion-module/base'
import type WebSocket from 'ws'
import {
	HttpError,
	PinMismatch,
	PinnedAgent,
	backoffMs,
	openStream,
	request,
	sameFingerprint,
	target,
	type ActionReply,
	type Info,
	type Target,
} from './client.js'
import { ALL_SCREENS, lookActive, lookLabel, type Looks } from './looks.js'

/** The API this module speaks; `/v1/info` must report at least this. */
const API_VERSION = 1
/** Kairo pings every 5 s; this long without one means it is gone. */
const SILENCE_MS = 15_000
/** How often to ask again while waiting for Kairo's pairing window. */
const PAIR_RETRY_MS = 3_000

const LAYERS = [
	{ id: 'slide', label: 'Slide text' },
	{ id: 'background', label: 'Background' },
	{ id: 'audio', label: 'Audio' },
	{ id: 'messages', label: 'Messages' },
	{ id: 'props', label: 'Props' },
	{ id: 'camera', label: 'Video' },
] as const

interface Config {
	bonjour_host?: string | null
	host?: string
	port?: number
	reset_pairing?: boolean
	[key: string]: any
}

interface Secrets {
	token?: string
	fingerprint?: string
	[key: string]: any
}

interface State {
	text?: { onAir?: boolean; reference?: string | null }
	navigation?: { source?: 'scripture' | 'lyrics' | 'document' | null }
	document?: { page: number; count: number } | null
	media?: { live?: boolean; paused?: boolean }
	layers?: Record<string, boolean>
	looks?: Looks
}

const SOURCES = [
	{ id: 'scripture', label: 'Scripture' },
	{ id: 'lyrics', label: 'Lyrics' },
	{ id: 'document', label: 'Slides' },
] as const

const MEDIA = [
	{ id: 'media_toggle', label: 'Play or pause' },
	{ id: 'media_pause', label: 'Pause' },
	{ id: 'media_resume', label: 'Play' },
] as const

type Manifest = {
	config: Config
	secrets: Secrets
	actions: Record<string, { options: any }>
	feedbacks: Record<string, { type: 'boolean'; options: any }>
	variables: Record<string, any>
}

export default class KairoInstance extends InstanceBase<Manifest> {
	private config: Config = {}
	private secrets: Secrets = {}
	private state: State = {}
	private connected = false
	/** Kept while offline, so the look choices and presets stay. */
	private looks: Looks = { items: [], screens: [] }
	private ws: WebSocket | null = null
	private timer: NodeJS.Timeout | null = null
	private silence: NodeJS.Timeout | null = null
	private attempt = 0
	/** Bumped on every (re)configure: stale callbacks see it changed and stop. */
	private generation = 0

	async init(config: Config, _isFirstInit: boolean, secrets: Secrets): Promise<void> {
		this.define()
		this.setVariableDefinitions({
			connection: { name: 'Connection: ok, offline or pairing' },
			text_on_air: { name: 'Slide text is on air (true or false)' },
			slide_reference: { name: 'What the slide text shows, such as John 3:16' },
			navigation_source: { name: 'What Next and Previous step: scripture, lyrics, document or none' },
			document_page: { name: 'The live slide deck’s page number' },
			document_count: { name: 'The live slide deck’s page count' },
			media_paused: { name: 'Live video is paused (true or false)' },
		})
		await this.configUpdated(config, secrets)
	}

	/** Again whenever Kairo's looks or screens change: they are the choices. */
	private define(): void {
		this.setActionDefinitions(this.actions())
		this.setFeedbackDefinitions(this.feedbacks())
		this.setPresetDefinitions(...this.presets())
	}

	private updateLooks(looks: Looks | undefined): void {
		if (!looks) return
		const names = (l: Looks) =>
			JSON.stringify([l.items.map((i) => [i.id, i.name, i.kind]), l.screens.map((s) => [s.id, s.name])])
		const changed = names(looks) !== names(this.looks)
		this.looks = looks
		if (changed) this.define()
	}

	private lookOptions() {
		const items = this.looks.items.map((l) => ({ id: l.id, label: lookLabel(l) }))
		return [
			{ type: 'dropdown', id: 'look', label: 'Look', default: items[0]?.id ?? '', choices: items },
			{
				type: 'dropdown',
				id: 'screen',
				label: 'Screen',
				default: ALL_SCREENS,
				choices: [
					{ id: ALL_SCREENS, label: 'All screens' },
					...this.looks.screens.map((s) => ({ id: s.id, label: s.name })),
				],
			},
		]
	}

	async configUpdated(config: Config, secrets: Secrets): Promise<void> {
		this.config = config
		this.secrets = secrets ?? {}
		if (config.reset_pairing) {
			// Forget Kairo, so the next contact pairs (and pins) again.
			this.secrets = {}
			this.config = { ...config, reset_pairing: false }
			this.saveConfig(this.config, this.secrets)
		}
		this.stop()
		this.generation++
		this.attempt = 0
		// Never awaited: init must not wait for the network.
		void this.connect(this.generation)
	}

	async destroy(): Promise<void> {
		this.generation++
		this.stop()
	}

	getConfigFields(): SomeCompanionConfigField[] {
		return [
			{
				type: 'static-text',
				id: 'intro',
				label: '',
				width: 12,
				value:
					'In Kairo, open Settings › Remote Control, turn on “Allow remote control” and click “Pair a device”. Then pick Kairo below.',
			},
			{ type: 'bonjour-device', id: 'bonjour_host', label: 'Kairo', width: 6 },
			{
				type: 'textinput',
				id: 'host',
				label: 'Kairo address',
				width: 6,
				isVisibleExpression: '!$(options:bonjour_host)',
				default: '',
			},
			{
				type: 'number',
				id: 'port',
				label: 'Port',
				width: 3,
				isVisibleExpression: '!$(options:bonjour_host)',
				default: 47800,
				min: 1,
				max: 65535,
			},
			{
				type: 'checkbox',
				id: 'reset_pairing',
				label: 'Forget pairing and pair again',
				width: 6,
				default: false,
			},
		] as SomeCompanionConfigField[]
	}

	// ── Connection ────────────────────────────────────────────────────────

	private stop(): void {
		if (this.timer) clearTimeout(this.timer)
		if (this.silence) clearTimeout(this.silence)
		this.timer = null
		this.silence = null
		const ws = this.ws
		this.ws = null
		ws?.removeAllListeners()
		ws?.on('error', () => {})
		ws?.terminate()
		this.setConnected(false)
	}

	private later(generation: number, ms: number): void {
		if (generation !== this.generation) return
		if (this.timer) clearTimeout(this.timer)
		this.timer = setTimeout(() => void this.connect(generation), ms)
	}

	private retry(generation: number): void {
		this.later(generation, backoffMs(this.attempt++))
	}

	private async connect(generation: number): Promise<void> {
		if (generation !== this.generation) return
		const to = target(this.config.bonjour_host, this.config.host, this.config.port)
		if (!to) {
			this.updateStatus(InstanceStatus.BadConfig, 'Pick Kairo from the list, or enter its address')
			return
		}
		const pin = this.secrets.fingerprint ?? null
		const agent = new PinnedAgent(pin)
		this.updateStatus(InstanceStatus.Connecting)
		let info: Info
		try {
			info = await request<Info>(to, agent, 'GET', '/v1/info', { timeoutMs: 5000 })
		} catch (err) {
			if (generation !== this.generation) return
			if (err instanceof PinMismatch) {
				this.updateStatus(InstanceStatus.AuthenticationFailure, err.message + ' (tick “Forget pairing”)')
				return
			}
			this.updateStatus(InstanceStatus.ConnectionFailure, (err as Error).message)
			this.retry(generation)
			return
		}
		if (generation !== this.generation) return
		if (!(info.apiVersion >= API_VERSION)) {
			this.updateStatus(InstanceStatus.BadConfig, 'Update Kairo to use this module')
			return
		}
		if (!this.secrets.token) {
			await this.pair(generation, to, agent)
			return
		}
		this.stream(generation, to, agent, this.secrets.token)
	}

	private async pair(generation: number, to: Target, agent: PinnedAgent): Promise<void> {
		this.setVariableValues({ connection: 'pairing' })
		this.updateStatus(InstanceStatus.Connecting, 'Click Allow in Kairo')
		let reply: { token: string; fingerprint: string }
		try {
			reply = await request(to, agent, 'POST', '/v1/pair', {
				body: { clientName: `${os.hostname().replace(/\.local$/, '')} (${this.label})` },
				// The operator has a minute to answer.
				timeoutMs: 70_000,
			})
		} catch (err) {
			if (generation !== this.generation) return
			const status = err instanceof HttpError ? err.status : 0
			if (status === 403 || status === 429) {
				this.updateStatus(
					this.secrets.fingerprint ? InstanceStatus.AuthenticationFailure : InstanceStatus.Connecting,
					status === 429 ? 'Another device is pairing with Kairo' : 'Open pairing in Kairo (Settings › Remote Control)',
				)
				this.later(generation, PAIR_RETRY_MS)
				return
			}
			this.updateStatus(InstanceStatus.ConnectionFailure, (err as Error).message)
			this.retry(generation)
			return
		}
		if (generation !== this.generation) return
		// The certificate this connection saw must be the one Kairo names.
		if (!agent.seen || !sameFingerprint(agent.seen, reply.fingerprint)) {
			this.updateStatus(InstanceStatus.AuthenticationFailure, 'Kairo’s certificate did not match its reply')
			return
		}
		this.secrets = { token: reply.token, fingerprint: reply.fingerprint }
		this.saveConfig(this.config, this.secrets)
		this.attempt = 0
		this.stream(generation, to, new PinnedAgent(reply.fingerprint), reply.token)
	}

	private stream(generation: number, to: Target, agent: PinnedAgent, token: string): void {
		const ws = openStream(to, agent, token)
		this.ws = ws
		// Kairo accepted the token on this connection.
		let accepted = false
		const alive = () => {
			if (this.silence) clearTimeout(this.silence)
			this.silence = setTimeout(() => ws.terminate(), SILENCE_MS)
		}
		ws.on('open', alive)
		ws.on('ping', alive)
		ws.on('message', (data) => {
			alive()
			let message: any
			try {
				message = JSON.parse(data.toString())
			} catch {
				return
			}
			if (message?.type !== 'state') return
			accepted = true
			this.state = message.state ?? {}
			this.updateLooks(this.state.looks)
			this.attempt = 0
			this.updateStatus(InstanceStatus.Ok)
			this.setConnected(true)
		})
		ws.on('error', (err) => this.log('debug', `Kairo stream: ${err.message}`))
		ws.on('close', (code) => {
			if (this.ws !== ws || generation !== this.generation) return
			this.ws = null
			if (this.silence) clearTimeout(this.silence)
			this.setConnected(false)
			// Kairo also closes with 4401 when it quits or remote control is turned
			// off, so only a token refused on connecting counts as revoked.
			if (code === 4401 && !accepted) {
				// Revoked in Kairo: forget the token, keep the pin, pair again
				// as soon as the operator opens pairing.
				this.secrets = { fingerprint: this.secrets.fingerprint }
				this.saveConfig(this.config, this.secrets)
				this.updateStatus(InstanceStatus.AuthenticationFailure, 'Pair again in Kairo')
				this.later(generation, PAIR_RETRY_MS)
				return
			}
			this.updateStatus(InstanceStatus.Disconnected, 'Kairo is offline')
			this.retry(generation)
		})
	}

	private setConnected(connected: boolean): void {
		this.connected = connected
		if (!connected) this.state = {}
		const s = this.state
		this.setVariableValues({
			connection: connected ? 'ok' : 'offline',
			text_on_air: Boolean(s.text?.onAir),
			slide_reference: s.text?.reference ?? '',
			navigation_source: s.navigation?.source ?? 'none',
			document_page: s.document?.page ?? 0,
			document_count: s.document?.count ?? 0,
			media_paused: Boolean(s.media?.paused),
		})
		this.checkAllFeedbacks()
	}

	// ── Actions, feedbacks, presets ─────────────────────────────────────

	private async act(name: string, body: unknown): Promise<void> {
		const to = target(this.config.bonjour_host, this.config.host, this.config.port)
		const token = this.secrets.token
		if (!to || !token || !this.secrets.fingerprint) {
			this.log('warn', 'Kairo is not paired yet')
			return
		}
		try {
			// Resolves once Kairo applied it, so button steps can wait on it.
			const reply = await request<ActionReply>(to, new PinnedAgent(this.secrets.fingerprint), 'POST', `/v1/actions/${name}`, {
				token,
				body,
				timeoutMs: 4500,
			})
			if (reply.outcome === 'failed') this.log('error', `Kairo: ${reply.message ?? 'failed'}`)
			else if (reply.outcome !== 'applied') this.log('warn', `Kairo: ${reply.outcome}`)
		} catch (err) {
			this.log('error', `Kairo: ${(err as Error).message}`)
		}
	}

	private actions() {
		return {
			clear_layer: {
				name: 'Clear a layer',
				options: [
					{
						type: 'dropdown',
						id: 'layer',
						label: 'Layer',
						default: 'slide',
						choices: LAYERS.map((l) => ({ id: l.id, label: l.label })),
					},
				],
				callback: async (event: any) => this.act('clear_layer', { layer: event.options.layer }),
			},
			clear_all: {
				name: 'Clear all',
				options: [],
				callback: async () => this.act('clear_all', {}),
			},
			next: {
				name: 'Next (scripture, lyric or slide on air)',
				options: [],
				callback: async () => this.act('next', {}),
			},
			previous: {
				name: 'Previous (scripture, lyric or slide on air)',
				options: [],
				callback: async () => this.act('previous', {}),
			},
			set_look: {
				name: 'Switch look',
				options: this.lookOptions(),
				callback: async (event: any) => {
					const { look, screen } = event.options
					await this.act('set_look', screen === ALL_SCREENS ? { look } : { look, screen })
				},
			},
			media: {
				name: 'Play or pause live video',
				options: [
					{
						type: 'dropdown',
						id: 'action',
						label: 'Do',
						default: 'media_toggle',
						choices: MEDIA.map((m) => ({ id: m.id, label: m.label })),
					},
				],
				callback: async (event: any) => this.act(event.options.action, {}),
			},
		} as any
	}

	private feedbacks() {
		return {
			connected: {
				type: 'boolean',
				name: 'Kairo is connected',
				defaultStyle: { bgcolor: combineRgb(0, 0, 0) },
				options: [],
				callback: () => this.connected,
			},
			offline: {
				type: 'boolean',
				name: 'Kairo is offline',
				defaultStyle: { bgcolor: combineRgb(40, 40, 40), color: combineRgb(120, 120, 120) },
				options: [],
				callback: () => !this.connected,
			},
			layer_on: {
				type: 'boolean',
				name: 'A layer is on air',
				defaultStyle: { bgcolor: combineRgb(200, 0, 0), color: combineRgb(255, 255, 255) },
				options: [
					{
						type: 'dropdown',
						id: 'layer',
						label: 'Layer',
						default: 'slide',
						choices: LAYERS.map((l) => ({ id: l.id, label: l.label })),
					},
				],
				callback: (feedback: any) => Boolean(this.state.layers?.[feedback.options.layer]),
			},
			navigation_source: {
				type: 'boolean',
				name: 'Next and Previous step this',
				defaultStyle: { bgcolor: combineRgb(0, 90, 160), color: combineRgb(255, 255, 255) },
				options: [
					{
						type: 'dropdown',
						id: 'source',
						label: 'Source',
						default: 'lyrics',
						choices: SOURCES.map((s) => ({ id: s.id, label: s.label })),
					},
				],
				callback: (feedback: any) => this.state.navigation?.source === feedback.options.source,
			},
			look_active: {
				type: 'boolean',
				name: 'A look is in use',
				defaultStyle: { bgcolor: combineRgb(0, 120, 60), color: combineRgb(255, 255, 255) },
				options: this.lookOptions(),
				callback: (feedback: any) => lookActive(this.state.looks, feedback.options.look, feedback.options.screen),
			},
			media_paused: {
				type: 'boolean',
				name: 'Live video is paused',
				defaultStyle: { bgcolor: combineRgb(200, 140, 0), color: combineRgb(0, 0, 0) },
				options: [],
				callback: () => Boolean(this.state.media?.paused),
			},
		} as any
	}

	private presets(): [CompanionPresetSection<Manifest>[], CompanionPresetDefinitions<Manifest>] {
		const presets: CompanionPresetDefinitions<Manifest> = {}
		for (const layer of LAYERS) {
			presets[`clear_${layer.id}`] = {
				type: 'simple',
				name: `Clear ${layer.label.toLowerCase()}`,
				style: {
					text: `CLEAR\\n${layer.label.toUpperCase()}`,
					size: '14',
					color: combineRgb(255, 255, 255),
					bgcolor: combineRgb(0, 0, 0),
				},
				steps: [{ down: [{ actionId: 'clear_layer', options: { layer: layer.id } }], up: [] }],
				feedbacks: [
					{
						feedbackId: 'layer_on',
						options: { layer: layer.id },
						style: { bgcolor: combineRgb(200, 0, 0), color: combineRgb(255, 255, 255) },
					},
					// Last, so an offline button never looks live.
					{
						feedbackId: 'offline',
						options: {},
						style: { bgcolor: combineRgb(40, 40, 40), color: combineRgb(120, 120, 120) },
					},
				],
			} as any
		}
		const offline = {
			feedbackId: 'offline',
			options: {},
			style: { bgcolor: combineRgb(40, 40, 40), color: combineRgb(120, 120, 120) },
		}
		const button = (text: string, actionId: string, options: object, feedbacks: object[]) =>
			({
				type: 'simple',
				name: text.replace('\\n', ' '),
				style: { text, size: '14', color: combineRgb(255, 255, 255), bgcolor: combineRgb(0, 0, 0) },
				steps: [{ down: [{ actionId, options }], up: [] }],
				// Offline last, so an offline button never looks live.
				feedbacks: [...feedbacks, offline],
			}) as any
		presets.clear_all = button('CLEAR\\nALL', 'clear_all', {}, [])
		presets.previous = button('PREVIOUS', 'previous', {}, [])
		presets.next = button('NEXT', 'next', {}, [])
		presets.media_toggle = button('VIDEO\\nPLAY/PAUSE', 'media', { action: 'media_toggle' }, [
			{
				feedbackId: 'media_paused',
				options: {},
				style: { bgcolor: combineRgb(200, 140, 0), color: combineRgb(0, 0, 0) },
			},
		])
		for (const look of this.looks.items) {
			const options = { look: look.id, screen: ALL_SCREENS }
			presets[`look_${look.id}`] = {
				...button(look.name, 'set_look', options, [
					{
						feedbackId: 'look_active',
						options,
						style: { bgcolor: combineRgb(0, 120, 60), color: combineRgb(255, 255, 255) },
					},
				]),
				name: lookLabel(look),
			}
		}
		const sections: CompanionPresetSection<Manifest>[] = [
			{ id: 'control', name: 'Control', definitions: ['previous', 'next', 'clear_all', 'media_toggle'] },
			{ id: 'clear', name: 'Clear', definitions: LAYERS.map((l) => `clear_${l.id}`) },
		]
		if (this.looks.items.length) {
			sections.push({ id: 'looks', name: 'Looks', definitions: this.looks.items.map((l) => `look_${l.id}`) })
		}
		return [sections, presets]
	}
}
