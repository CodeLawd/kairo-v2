import { NextResponse } from 'next/server'
import { updatesTarget } from '@/lib/releases'

// The address installed apps update from (`/updates/latest/download/latest-mac.yml`,
// `/updates/download/v2.3.0/Kairo-2.3.0.dmg`): a redirect to the release files.
export async function GET(_request: Request, context: { params: Promise<{ path: string[] }> }): Promise<NextResponse> {
  const { path } = await context.params
  const target = updatesTarget(path)
  if (!target) return new NextResponse('Not found', { status: 404 })
  return NextResponse.redirect(target, 302)
}
