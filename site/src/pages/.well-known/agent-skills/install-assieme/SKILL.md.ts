import type { APIRoute } from 'astro';
import { skill } from '../../../../data/install-skill';

export const GET: APIRoute = () => new Response(skill);
