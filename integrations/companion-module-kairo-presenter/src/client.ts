// Talks to Kairo's remote-control API (plans/006-companion-control.md in the
// Kairo repo): HTTPS and WSS to a self-signed certificate that is pinned by
// its SHA-256 fingerprint on first use. Nothing is sent to a server whose
// certificate does not match the pin.

import https from 'node:https'
import tls from 'node:tls'
import type { Duplex } from 'node:stream'
import WebSocket from 'ws'

export interface Info {
	name: string
	version: string
	apiVersion: number
	pairing: boolean
	fingerprint: string
}

export interface ActionReply {
	outcome: 'applied' | 'at_end' | 'nothing_live' | 'failed'
	message?: string
}

/** A request failed with an HTTP status. */
export class HttpError extends Error {
	constructor(
		readonly status: number,
		message: string,
	) {
		super(message)
	}
}

/** The certificate is not the one paired with. */
export class PinMismatch extends Error {
	constructor(
		readonly expected: string,
		readonly seen: string,
	) {
		super("Kairo's identity changed: pair again")
	}
}

/** `AB:CD:…`, as Kairo reports it. */
export function sameFingerprint(a: string, b: string): boolean {
	const norm = (s: string) => s.replace(/[^0-9a-f]/gi, '').toUpperCase()
	return norm(a).length === 64 && norm(a) === norm(b)
}

/**
 * An HTTPS agent that hands out a socket only after its certificate matched
 * the pin. With no pin (first contact) it records what it saw, so pairing can
 * check that Kairo's reply names the same certificate.
 */
export class PinnedAgent extends https.Agent {
	seen: string | null = null

	constructor(private readonly pin: string | null) {
		super({ keepAlive: false })
	}

	override createConnection(
		options: tls.ConnectionOptions,
		callback?: (err: Error | null, socket: Duplex) => void,
	): Duplex | undefined {
		const socket = tls.connect({ ...options, rejectUnauthorized: false })
		socket.once('secureConnect', () => {
			const seen = socket.getPeerCertificate().fingerprint256 ?? ''
			this.seen = seen
			if (this.pin !== null && !sameFingerprint(this.pin, seen)) {
				socket.destroy()
				callback?.(new PinMismatch(this.pin, seen), socket)
				return
			}
			callback?.(null, socket)
		})
		socket.once('error', (err) => callback?.(err, socket))
		return undefined
	}
}

export interface Target {
	host: string
	port: number
}

/** `10.0.0.1:47800` from a bonjour-device field, or a manual host and port. */
export function target(bonjour: unknown, host: unknown, port: unknown): Target | null {
	if (typeof bonjour === 'string' && bonjour.includes(':')) {
		const at = bonjour.lastIndexOf(':')
		const p = Number(bonjour.slice(at + 1))
		const h = bonjour.slice(0, at).replace(/^\[|\]$/g, '')
		if (h && Number.isInteger(p) && p > 0) return { host: h, port: p }
	}
	if (typeof host === 'string' && host.trim()) {
		const p = Number(port)
		return { host: host.trim(), port: Number.isInteger(p) && p > 0 ? p : 47800 }
	}
	return null
}

export async function request<T>(
	to: Target,
	agent: PinnedAgent,
	method: 'GET' | 'POST',
	path: string,
	options: { token?: string; body?: unknown; timeoutMs: number },
): Promise<T> {
	const body = options.body === undefined ? undefined : JSON.stringify(options.body)
	return new Promise<T>((resolve, reject) => {
		const req = https.request(
			{
				host: to.host,
				port: to.port,
				method,
				path,
				agent,
				// The pin, not a CA, says who this is.
				servername: 'kairo.local',
				headers: {
					'Content-Type': 'application/json',
					...(body ? { 'Content-Length': Buffer.byteLength(body) } : {}),
					...(options.token ? { Authorization: `Bearer ${options.token}` } : {}),
				},
				timeout: options.timeoutMs,
			},
			(res) => {
				const chunks: Buffer[] = []
				res.on('data', (c: Buffer) => chunks.push(c))
				res.on('end', () => {
					const text = Buffer.concat(chunks).toString('utf8')
					let json: any = null
					try {
						json = text ? JSON.parse(text) : null
					} catch {
						// Not JSON: reported by status below.
					}
					const status = res.statusCode ?? 0
					if (status >= 200 && status < 300) resolve(json as T)
					else if (status === 500 && json?.outcome) resolve(json as T)
					else reject(new HttpError(status, json?.error ?? `HTTP ${status}`))
				})
			},
		)
		req.on('timeout', () => req.destroy(new Error('Kairo did not answer in time')))
		req.on('error', reject)
		if (body) req.write(body)
		req.end()
	})
}

/** The state stream: the token first, then snapshots. */
export function openStream(to: Target, agent: PinnedAgent, token: string): WebSocket {
	const ws = new WebSocket(`wss://${to.host}:${to.port}/v1/state`, {
		agent,
		rejectUnauthorized: false,
		handshakeTimeout: 5000,
	})
	ws.once('open', () => ws.send(JSON.stringify({ token })))
	return ws
}

/** 1, 2, 5, 10, 10, … seconds. */
export function backoffMs(attempt: number): number {
	return [1000, 2000, 5000][attempt] ?? 10000
}
