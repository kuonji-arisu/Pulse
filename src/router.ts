import { createMemoryHistory, createRouter } from "vue-router";
import Home from "./pages/Home.vue";
import Preferences from "./pages/Preferences.vue";
import DeviceDetails from "./pages/DeviceDetails.vue";

export const router = createRouter({
  history: createMemoryHistory(),
  routes: [
    { name: "home", path: "/", component: Home, meta: { title: "Pulse" } },
    {
      name: "settings",
      path: "/settings",
      component: Preferences,
      meta: { title: "设置" },
    },
    {
      name: "device",
      path: "/devices/:id",
      props: true,
      component: DeviceDetails,
      meta: { title: "设备详情" },
    },
    { path: "/:pathMatch(.*)*", redirect: "/" },
  ],
});
