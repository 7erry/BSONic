import { readFile } from "node:fs/promises";
import path from "node:path";
import { NextResponse } from "next/server";

export async function GET(): Promise<NextResponse> {
   const bytes = await readFile(path.join(process.cwd(), "..", "logo.png"));
   return new NextResponse(bytes, {
      headers: {
         "Content-Type": "image/png",
         "Cache-Control": "public, max-age=86400, stale-while-revalidate=604800",
      },
   });
}
