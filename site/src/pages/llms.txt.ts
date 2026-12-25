import type { APIRoute } from 'astro';
import { plain } from '../data/plain';

export const GET: APIRoute = async ({ site }) => new Response(await plain('', site!));
