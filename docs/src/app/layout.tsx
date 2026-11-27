import type { Metadata } from "next";
import { ThemeProvider } from "@/components/ThemeProvider";
import { Navbar } from "@/components/Navbar";
import { getAllDocs, getSearchRecords } from "@/lib/docs";
import "./globals.css";
import "@fontsource-variable/inter";
import "@fontsource-variable/jetbrains-mono";

const BASE_URL = "https://fyrodb.vercel.app";

const description = "Redis2Mongo is a Redis-compatible in-memory database written in Rust, with a MongoDB Atlas OP_MSG cache proxy. Explore setup guides, commands, and measured GET and SET throughput.";

export const metadata: Metadata = {
   title: {
      default: "Redis2Mongo — Redis-compatible database and MongoDB Atlas cache proxy",
      template: "%s | Redis2Mongo Docs",
   },
   description,
   keywords: [
      "Redis2Mongo",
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
   metadataBase: new URL(BASE_URL),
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
      url: BASE_URL,
      siteName: "Redis2Mongo",
      title: "Redis2Mongo — Redis-compatible database and MongoDB Atlas cache proxy",
      description,
      images: [
         {
            url: `${BASE_URL}/logo.png`,
            width: 512,
            height: 512,
            alt: "Redis2Mongo Logo",
         },
      ],
      locale: "en_US",
   },
   twitter: {
      card: "summary_large_image",
      title: "Redis2Mongo — Redis-compatible database and MongoDB Atlas cache proxy",
      description,
      images: [`${BASE_URL}/logo.png`],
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
