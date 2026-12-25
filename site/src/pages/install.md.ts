import type { APIRoute } from 'astro';
import { install } from '../data/install-skill';

export const GET: APIRoute = () => new Response(install);
