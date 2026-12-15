// Minimal Vulkan presenter used to exercise the Zyrax layer end-to-end,
// including a 32-bit build (`c++ -m32`).
//
// Creates an X11 window, a swapchain and a render pass that clears the image,
// then presents frames. It handles the swapchain rebuild the layer requests
// when it attaches (VK_ERROR_OUT_OF_DATE_KHR). The Zyrax layer hooks
// vkCreateSwapchainKHR/vkQueuePresentKHR, so its stats file shows whether the
// upscale engaged. No input handling or real drawing is needed.
//
// Usage: present-smoke [frames]   (default 3600; pass 0 to loop forever)
#define VK_USE_PLATFORM_XLIB_KHR
#include <X11/Xlib.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <vulkan/vulkan.h>
#include <vulkan/vulkan_xlib.h>

#define DIE(msg)                                     \
    do {                                             \
        fprintf(stderr, "present-smoke: %s\n", msg); \
        return 1;                                    \
    } while (0)

#define TRY(expr)                                                    \
    do {                                                             \
        VkResult r_ = (expr);                                        \
        if (r_ != VK_SUCCESS) {                                      \
            fprintf(stderr, "present-smoke: %s -> %d\n", #expr, r_); \
            return 1;                                                \
        }                                                            \
    } while (0)

struct Swap {
    VkSwapchainKHR swapchain = VK_NULL_HANDLE;
    uint32_t count = 0;
    VkImage* images = nullptr;
    VkImageView* views = nullptr;
    VkFramebuffer* fbs = nullptr;
    VkExtent2D extent{0, 0};
};

static void destroySwap(VkDevice device, Swap* s) {
    for (uint32_t i = 0; i < s->count; ++i) {
        if (s->fbs && s->fbs[i]) vkDestroyFramebuffer(device, s->fbs[i], nullptr);
        if (s->views && s->views[i]) vkDestroyImageView(device, s->views[i], nullptr);
    }
    free(s->fbs);
    free(s->views);
    free(s->images);
    if (s->swapchain) vkDestroySwapchainKHR(device, s->swapchain, nullptr);
    *s = Swap{};
}

static int buildSwap(VkDevice device, VkPhysicalDevice gpu, VkSurfaceKHR surface,
                     VkRenderPass renderPass, VkFormat format, VkSwapchainKHR old, Swap* s) {
    VkSurfaceCapabilitiesKHR caps;
    TRY(vkGetPhysicalDeviceSurfaceCapabilitiesKHR(gpu, surface, &caps));

    uint32_t modeCount = 0;
    TRY(vkGetPhysicalDeviceSurfacePresentModesKHR(gpu, surface, &modeCount, nullptr));
    VkPresentModeKHR* modes = (VkPresentModeKHR*)calloc(modeCount ? modeCount : 1, sizeof(*modes));
    if (modeCount) TRY(vkGetPhysicalDeviceSurfacePresentModesKHR(gpu, surface, &modeCount, modes));
    VkPresentModeKHR presentMode = VK_PRESENT_MODE_FIFO_KHR;
    for (uint32_t i = 0; i < modeCount; ++i) {
        if (modes[i] == VK_PRESENT_MODE_FIFO_KHR) presentMode = modes[i];
    }
    free(modes);

    VkExtent2D extent = caps.currentExtent;
    if (extent.width == UINT32_MAX || extent.height == UINT32_MAX) {
        extent.width = 640;
        extent.height = 480;
        if (extent.width < caps.minImageExtent.width) extent.width = caps.minImageExtent.width;
        if (extent.width > caps.maxImageExtent.width) extent.width = caps.maxImageExtent.width;
        if (extent.height < caps.minImageExtent.height) extent.height = caps.minImageExtent.height;
        if (extent.height > caps.maxImageExtent.height) extent.height = caps.maxImageExtent.height;
    }

    VkCompositeAlphaFlagBitsKHR alpha = VK_COMPOSITE_ALPHA_OPAQUE_BIT_KHR;
    if (!(caps.supportedCompositeAlpha & alpha)) {
        alpha = VK_COMPOSITE_ALPHA_INHERIT_BIT_KHR;
        if (!(caps.supportedCompositeAlpha & alpha)) alpha = VK_COMPOSITE_ALPHA_PRE_MULTIPLIED_BIT_KHR;
        if (!(caps.supportedCompositeAlpha & alpha)) alpha = VK_COMPOSITE_ALPHA_POST_MULTIPLIED_BIT_KHR;
    }

    uint32_t imageCount = caps.minImageCount + 1;
    if (caps.maxImageCount && imageCount > caps.maxImageCount) imageCount = caps.maxImageCount;

    VkSwapchainCreateInfoKHR ci{VK_STRUCTURE_TYPE_SWAPCHAIN_CREATE_INFO_KHR};
    ci.surface = surface;
    ci.minImageCount = imageCount;
    ci.imageFormat = format;
    ci.imageColorSpace = VK_COLOR_SPACE_SRGB_NONLINEAR_KHR;
    ci.imageExtent = extent;
    ci.imageArrayLayers = 1;
    ci.imageUsage = VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT | VK_IMAGE_USAGE_TRANSFER_SRC_BIT;
    ci.imageSharingMode = VK_SHARING_MODE_EXCLUSIVE;
    ci.preTransform = caps.currentTransform;
    ci.compositeAlpha = alpha;
    ci.presentMode = presentMode;
    ci.clipped = VK_TRUE;
    ci.oldSwapchain = old;
    TRY(vkCreateSwapchainKHR(device, &ci, nullptr, &s->swapchain));

    TRY(vkGetSwapchainImagesKHR(device, s->swapchain, &s->count, nullptr));
    s->images = (VkImage*)calloc(s->count, sizeof(*s->images));
    s->views = (VkImageView*)calloc(s->count, sizeof(*s->views));
    s->fbs = (VkFramebuffer*)calloc(s->count, sizeof(*s->fbs));
    TRY(vkGetSwapchainImagesKHR(device, s->swapchain, &s->count, s->images));

    for (uint32_t i = 0; i < s->count; ++i) {
        VkImageViewCreateInfo vci{VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO};
        vci.image = s->images[i];
        vci.viewType = VK_IMAGE_VIEW_TYPE_2D;
        vci.format = format;
        vci.subresourceRange.aspectMask = VK_IMAGE_ASPECT_COLOR_BIT;
        vci.subresourceRange.levelCount = 1;
        vci.subresourceRange.layerCount = 1;
        TRY(vkCreateImageView(device, &vci, nullptr, &s->views[i]));
        VkFramebufferCreateInfo fci{VK_STRUCTURE_TYPE_FRAMEBUFFER_CREATE_INFO};
        fci.renderPass = renderPass;
        fci.attachmentCount = 1;
        fci.pAttachments = &s->views[i];
        fci.width = extent.width;
        fci.height = extent.height;
        fci.layers = 1;
        TRY(vkCreateFramebuffer(device, &fci, nullptr, &s->fbs[i]));
    }
    s->extent = extent;
    return 0;
}

int main(int argc, char** argv) {
    int maxFrames = argc > 1 ? atoi(argv[1]) : 3600;

    Display* dpy = XOpenDisplay(nullptr);
    if (!dpy) DIE("cannot open X display (set DISPLAY)");
    int screen = DefaultScreen(dpy);
    Window win = XCreateSimpleWindow(dpy, RootWindow(dpy, screen), 0, 0, 640, 480, 0,
                                     BlackPixel(dpy, screen), BlackPixel(dpy, screen));
    XStoreName(dpy, win, "zyrax-present-smoke");
    printf("present-smoke: window=0x%lx\n", (unsigned long)win);
    fflush(stdout);
    XMapWindow(dpy, win);
    XFlush(dpy);
    usleep(200 * 1000);

    VkApplicationInfo app{VK_STRUCTURE_TYPE_APPLICATION_INFO};
    app.apiVersion = VK_API_VERSION_1_1;
    const char* instExt[] = {VK_KHR_SURFACE_EXTENSION_NAME, VK_KHR_XLIB_SURFACE_EXTENSION_NAME};
    VkInstanceCreateInfo ici{VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO};
    ici.pApplicationInfo = &app;
    ici.enabledExtensionCount = 2;
    ici.ppEnabledExtensionNames = instExt;
    VkInstance instance = VK_NULL_HANDLE;
    TRY(vkCreateInstance(&ici, nullptr, &instance));

    VkXlibSurfaceCreateInfoKHR sci{VK_STRUCTURE_TYPE_XLIB_SURFACE_CREATE_INFO_KHR};
    sci.dpy = dpy;
    sci.window = win;
    VkSurfaceKHR surface = VK_NULL_HANDLE;
    TRY(vkCreateXlibSurfaceKHR(instance, &sci, nullptr, &surface));

    uint32_t gpuCount = 1;
    TRY(vkEnumeratePhysicalDevices(instance, &gpuCount, nullptr));
    if (gpuCount == 0) DIE("no Vulkan physical device");
    VkPhysicalDevice* gpus = (VkPhysicalDevice*)calloc(gpuCount, sizeof(VkPhysicalDevice));
    TRY(vkEnumeratePhysicalDevices(instance, &gpuCount, gpus));

    VkPhysicalDevice gpu = VK_NULL_HANDLE;
    uint32_t family = 0;
    for (uint32_t g = 0; g < gpuCount && !gpu; ++g) {
        uint32_t count = 0;
        vkGetPhysicalDeviceQueueFamilyProperties(gpus[g], &count, nullptr);
        VkQueueFamilyProperties* props = (VkQueueFamilyProperties*)calloc(count, sizeof(*props));
        vkGetPhysicalDeviceQueueFamilyProperties(gpus[g], &count, props);
        for (uint32_t f = 0; f < count; ++f) {
            VkBool32 present = VK_FALSE;
            vkGetPhysicalDeviceSurfaceSupportKHR(gpus[g], f, surface, &present);
            if ((props[f].queueFlags & VK_QUEUE_GRAPHICS_BIT) && present) {
                gpu = gpus[g];
                family = f;
                break;
            }
        }
        free(props);
    }
    free(gpus);
    if (!gpu) DIE("no queue family with graphics + present");

    float priority = 1.0f;
    VkDeviceQueueCreateInfo qci{VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO};
    qci.queueFamilyIndex = family;
    qci.queueCount = 1;
    qci.pQueuePriorities = &priority;
    const char* devExt[] = {VK_KHR_SWAPCHAIN_EXTENSION_NAME};
    VkDeviceCreateInfo dci{VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO};
    dci.queueCreateInfoCount = 1;
    dci.pQueueCreateInfos = &qci;
    dci.enabledExtensionCount = 1;
    dci.ppEnabledExtensionNames = devExt;
    VkDevice device = VK_NULL_HANDLE;
    TRY(vkCreateDevice(gpu, &dci, nullptr, &device));
    VkQueue queue = VK_NULL_HANDLE;
    vkGetDeviceQueue(device, family, 0, &queue);

    uint32_t formatCount = 0;
    TRY(vkGetPhysicalDeviceSurfaceFormatsKHR(gpu, surface, &formatCount, nullptr));
    if (formatCount == 0) DIE("surface exposes no formats");
    VkSurfaceFormatKHR* formats = (VkSurfaceFormatKHR*)calloc(formatCount, sizeof(*formats));
    TRY(vkGetPhysicalDeviceSurfaceFormatsKHR(gpu, surface, &formatCount, formats));
    VkFormat format = formats[0].format;
    for (uint32_t i = 0; i < formatCount; ++i) {
        if (formats[i].format == VK_FORMAT_B8G8R8A8_UNORM &&
            formats[i].colorSpace == VK_COLOR_SPACE_SRGB_NONLINEAR_KHR) {
            format = formats[i].format;
            break;
        }
    }
    free(formats);

    VkAttachmentDescription att{};
    att.format = format;
    att.samples = VK_SAMPLE_COUNT_1_BIT;
    att.loadOp = VK_ATTACHMENT_LOAD_OP_CLEAR;
    att.storeOp = VK_ATTACHMENT_STORE_OP_STORE;
    att.stencilLoadOp = VK_ATTACHMENT_LOAD_OP_DONT_CARE;
    att.stencilStoreOp = VK_ATTACHMENT_STORE_OP_DONT_CARE;
    att.initialLayout = VK_IMAGE_LAYOUT_UNDEFINED;
    att.finalLayout = VK_IMAGE_LAYOUT_PRESENT_SRC_KHR;
    VkAttachmentReference ref{0, VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL};
    VkSubpassDescription sub{};
    sub.pipelineBindPoint = VK_PIPELINE_BIND_POINT_GRAPHICS;
    sub.colorAttachmentCount = 1;
    sub.pColorAttachments = &ref;
    VkSubpassDependency dep{};
    dep.srcSubpass = VK_SUBPASS_EXTERNAL;
    dep.dstSubpass = 0;
    dep.srcStageMask = VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT;
    dep.dstStageMask = VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT;
    dep.dstAccessMask = VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT;
    VkRenderPassCreateInfo rpci{VK_STRUCTURE_TYPE_RENDER_PASS_CREATE_INFO};
    rpci.attachmentCount = 1;
    rpci.pAttachments = &att;
    rpci.subpassCount = 1;
    rpci.pSubpasses = &sub;
    rpci.dependencyCount = 1;
    rpci.pDependencies = &dep;
    VkRenderPass renderPass = VK_NULL_HANDLE;
    TRY(vkCreateRenderPass(device, &rpci, nullptr, &renderPass));

    Swap swap;
    if (buildSwap(device, gpu, surface, renderPass, format, VK_NULL_HANDLE, &swap) != 0) {
        DIE("initial swapchain creation failed");
    }

    VkCommandPoolCreateInfo pci{VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO};
    pci.flags = VK_COMMAND_POOL_CREATE_RESET_COMMAND_BUFFER_BIT;
    pci.queueFamilyIndex = family;
    VkCommandPool pool = VK_NULL_HANDLE;
    TRY(vkCreateCommandPool(device, &pci, nullptr, &pool));
    VkCommandBufferAllocateInfo cai{VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO};
    cai.commandPool = pool;
    cai.level = VK_COMMAND_BUFFER_LEVEL_PRIMARY;
    cai.commandBufferCount = 1;
    VkCommandBuffer cmd = VK_NULL_HANDLE;
    TRY(vkAllocateCommandBuffers(device, &cai, &cmd));

    VkSemaphoreCreateInfo semci{VK_STRUCTURE_TYPE_SEMAPHORE_CREATE_INFO};
    VkSemaphore imageAvailable = VK_NULL_HANDLE, renderFinished = VK_NULL_HANDLE;
    TRY(vkCreateSemaphore(device, &semci, nullptr, &imageAvailable));
    TRY(vkCreateSemaphore(device, &semci, nullptr, &renderFinished));

    VkClearValue clear{};
    clear.color.float32[0] = 0.1f;
    clear.color.float32[1] = 0.1f;
    clear.color.float32[2] = 0.2f;
    clear.color.float32[3] = 1.0f;

    int presented = 0;
    for (;;) {
        if (maxFrames > 0 && presented >= maxFrames) break;
        uint32_t idx = 0;
        VkResult acq = vkAcquireNextImageKHR(device, swap.swapchain, 1000000000ull,
                                             imageAvailable, VK_NULL_HANDLE, &idx);
        if (acq == VK_ERROR_OUT_OF_DATE_KHR) {
            vkDeviceWaitIdle(device);
            Swap next;
            if (buildSwap(device, gpu, surface, renderPass, format, swap.swapchain, &next) != 0) {
                DIE("swapchain rebuild failed");
            }
            destroySwap(device, &swap);
            swap = next;
            continue;
        }
        if (acq != VK_SUCCESS && acq != VK_SUBOPTIMAL_KHR) {
            fprintf(stderr, "present-smoke: acquire -> %d\n", acq);
            break;
        }

        TRY(vkResetCommandBuffer(cmd, 0));
        VkCommandBufferBeginInfo bi{VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO};
        bi.flags = VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT_BIT;
        TRY(vkBeginCommandBuffer(cmd, &bi));
        VkRenderPassBeginInfo rbi{VK_STRUCTURE_TYPE_RENDER_PASS_BEGIN_INFO};
        rbi.renderPass = renderPass;
        rbi.framebuffer = swap.fbs[idx];
        rbi.renderArea.extent = swap.extent;
        rbi.clearValueCount = 1;
        rbi.pClearValues = &clear;
        vkCmdBeginRenderPass(cmd, &rbi, VK_SUBPASS_CONTENTS_INLINE);
        vkCmdEndRenderPass(cmd);
        TRY(vkEndCommandBuffer(cmd));

        VkSemaphore waitSem = imageAvailable, signalSem = renderFinished;
        VkPipelineStageFlags waitStage = VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT;
        VkSubmitInfo si{VK_STRUCTURE_TYPE_SUBMIT_INFO};
        si.waitSemaphoreCount = 1;
        si.pWaitSemaphores = &waitSem;
        si.pWaitDstStageMask = &waitStage;
        si.commandBufferCount = 1;
        si.pCommandBuffers = &cmd;
        si.signalSemaphoreCount = 1;
        si.pSignalSemaphores = &signalSem;
        TRY(vkQueueSubmit(queue, 1, &si, VK_NULL_HANDLE));

        VkPresentInfoKHR pi{VK_STRUCTURE_TYPE_PRESENT_INFO_KHR};
        pi.waitSemaphoreCount = 1;
        pi.pWaitSemaphores = &signalSem;
        pi.swapchainCount = 1;
        pi.pSwapchains = &swap.swapchain;
        pi.pImageIndices = &idx;
        VkResult pres = vkQueuePresentKHR(queue, &pi);
        // Serialize frames so a single pair of semaphores is always safe.
        vkQueueWaitIdle(queue);
        if (pres == VK_ERROR_OUT_OF_DATE_KHR || pres == VK_SUBOPTIMAL_KHR) {
            Swap next;
            if (buildSwap(device, gpu, surface, renderPass, format, swap.swapchain, &next) != 0) {
                DIE("swapchain rebuild after present failed");
            }
            destroySwap(device, &swap);
            swap = next;
            continue;
        }
        if (pres != VK_SUCCESS) {
            fprintf(stderr, "present-smoke: present -> %d\n", pres);
            break;
        }
        ++presented;
    }

    vkDeviceWaitIdle(device);
    fprintf(stderr, "present-smoke: presented %d frames (%ux%u)\n", presented, swap.extent.width,
            swap.extent.height);

    destroySwap(device, &swap);
    vkDestroySemaphore(device, imageAvailable, nullptr);
    vkDestroySemaphore(device, renderFinished, nullptr);
    vkDestroyCommandPool(device, pool, nullptr);
    vkDestroyRenderPass(device, renderPass, nullptr);
    vkDestroyDevice(device, nullptr);
    vkDestroySurfaceKHR(instance, surface, nullptr);
    vkDestroyInstance(instance, nullptr);
    XDestroyWindow(dpy, win);
    XCloseDisplay(dpy);
    return 0;
}
