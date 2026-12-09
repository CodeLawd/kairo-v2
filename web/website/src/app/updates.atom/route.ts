import { NextResponse } from 'next/server'
import { releasesAtom } from '@/lib/releases'

export function GET(): NextResponse {
  return NextResponse.redirect(releasesAtom, 302)
}
