import PathMapPage from "./PathMapPage.vue";
import LessonPage from "./LessonPage.vue";
import TeachingPage from "./TeachingPage.vue";
import { practiceTabName } from "@/shared/appMode.js";

export default [
  {
    path: "/learn/path",
    name: "path",
    component: PathMapPage,
    meta: { parent: practiceTabName },
  },
  {
    path: "/learn/path/teach/:nodeId",
    name: "path-teaching",
    component: TeachingPage,
    meta: { parent: "path" },
  },
  {
    path: "/learn/path/:sectionId",
    name: "path-lesson",
    component: LessonPage,
    meta: { parent: "path" },
  },
];