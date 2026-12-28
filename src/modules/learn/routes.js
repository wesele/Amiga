import LearnHubPage from "./LearnHubPage.vue";
import { isTvMode, isWebMode, practiceTabName } from "@/shared/appMode.js";

const routes = isWebMode || isTvMode
  ? [
      {
        path: "/learn",
        name: "learn",
        component: LearnHubPage,
      },
    ]
  : [
      {
        path: "/learn",
        name: "learn",
        component: () => import("@/modules/engine-learn/EngineHomePage.vue"),
      },
      {
        path: "/learn/hub",
        name: "learn-hub",
        component: LearnHubPage,
      },
      {
        path: "/learn/session",
        name: "engine-session",
        component: () => import("@/modules/engine-learn/EngineSessionPage.vue"),
        meta: { parent: "learn" },
      },
      {
        path: "/learn/placement",
        name: "engine-placement",
        component: () => import("@/modules/engine-learn/EnginePlacementPage.vue"),
        meta: { parent: "learn" },
      },
    ];

if (!isTvMode) {
  routes.push({
    path: "/translator",
    name: "translator",
    component: () => import("@/modules/ai-chat/ChatPage.vue"),
  });
}

if (!isTvMode && !isWebMode) {
  routes.push(
    {
      path: "/learn/teaching",
      name: "learn-teaching",
      component: () => import("./TeachingPage.vue"),
      meta: { parent: practiceTabName },
    },
    {
      path: "/learn/teaching/:topicId",
      name: "learn-teaching-classroom",
      component: () => import("@/modules/reading/ClassroomPage.vue"),
      props: true,
      meta: { parent: "learn-teaching" },
    },
  );
}

export default routes;
