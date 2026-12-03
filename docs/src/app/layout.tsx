import type { Metadata } from "next";
import { ThemeProvider } from "@/components/ThemeProvider";
import { Navbar } from "@/components/Navbar";
import { getAllDocs, getSearchRecords } from "@/lib/docs";
import "./globals.css";
import "@fontsource-variable/inter";
import "@fontsource-variable/jetbrains-mono";

const description = "BSONic is a Redis-compatible in-memory database written in Rust, with a MongoDB Atlas OP_MSG cache proxy. Explore setup guides, commands, and measured GET and SET throughput.";

export const metadata: Metadata = {
   title: {
      default: "BSONic — Redis-compatible database and MongoDB Atlas cache proxy",
      template: "%s | BSONic Docs",
   },
   description,
   keywords: [
      "BSONic",
      "Redis alternative",
      "Redis compatible",
      "Rust key-value store",
      "in-memory database",
      "RESP protocol",
      "key-value database Rust",
      "high performance database",
      "concurrent hashmap Rust",
      "Redis replacement",
      "in-memory cache Rust",
   ],
   alternates: {
      canonical: "/",
   },
   robots: {
      index: true,
      follow: true,
      googleBot: {
         index: true,
         follow: true,
         "max-video-preview": -1,
         "max-image-preview": "large",
         "max-snippet": -1,
      },
   },
   openGraph: {
      type: "website",
      siteName: "BSONic",
      title: "BSONic — Redis-compatible database and MongoDB Atlas cache proxy",
      description,
      images: [
         {
            url: "/logo.png",
            width: 512,
            height: 512,
            alt: "BSONic Logo",
         },
      ],
      locale: "en_US",
   },
   twitter: {
      card: "summary_large_image",
      title: "BSONic — Redis-compatible database and MongoDB Atlas cache proxy",
      description,
      images: ["/logo.png"],
   },
   icons: {
      icon: "/logo.png",
      shortcut: "/logo.png",
      apple: "/logo.png",
   },
};

export default function RootLayout({
   children,
}: {
   children: React.ReactNode;
}) {
   const docs = getAllDocs();
   return (
      <html lang="en" suppressHydrationWarning className="font-sans">
         <body className="min-h-screen flex flex-col" suppressHydrationWarning>
            <ThemeProvider>
               <Navbar docs={docs} searchRecords={getSearchRecords()} />
               {children}
            </ThemeProvider>
         </body>
      </html>
   );
}
