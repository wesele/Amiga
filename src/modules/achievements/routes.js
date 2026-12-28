import AchievementsPage from "./AchievementsPage.vue";

export default [
  {
    path: "/achievements",
    name: "achievements",
    component: AchievementsPage,
    meta: { parent: "profile" },
  },
];
