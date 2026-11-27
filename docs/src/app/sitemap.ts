import type { MetadataRoute } from "next";
import { getAllSlugs } from "@/lib/docs";

export default function sitemap(): MetadataRoute.Sitemap {
   const slugs = getAllSlugs();

   const docRoutes: MetadataRoute.Sitemap = slugs.map((slug) => ({
      url: `/docs/${slug}`,
      lastModified: new Date(),
      changeFrequency: "weekly",
      priority: 0.8,
   }));

   return [
      {
         url: "/",
         lastModified: new Date(),
         changeFrequency: "weekly",
         priority: 1.0,
      },
      ...docRoutes,
   ];
}
